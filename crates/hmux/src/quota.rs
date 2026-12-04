use crate::acp::process::terminate_process_tree;
use crate::config::{AgentDefinition, AgentQuotaConfig, MAX_QUOTA_STDOUT_BYTES};
use crate::discovery::{discover_system_proxy_env, resolve_executable_in_path};
use crate::protocol::{
    AgentQuotaSnapshot, QuotaBucket, QuotaDisplayMode, QuotaErrorKind, QuotaStatus, now_millis,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::{Mutex, Semaphore, watch};

const MAX_QUOTA_STDERR_KEEP_BYTES: usize = 4 * 1024;
const MAX_QUOTA_STDERR_READ_BYTES: usize = 16 * 1024;
const ERROR_CACHE_COOLDOWN_SECS: u64 = 10;
const MAX_CONCURRENT_QUOTA_COMMANDS: usize = 6;
const WARNING_REMAINING_THRESHOLD_PERCENT: f64 = 20.0;

#[derive(Debug, Clone)]
pub struct QuotaQueryContext {
    pub agent_id: String,
    pub agent_name: String,
    pub agent_command: String,
    pub agent_env: HashMap<String, String>,
}

impl From<&AgentDefinition> for QuotaQueryContext {
    fn from(agent: &AgentDefinition) -> Self {
        Self {
            agent_id: agent.id.clone(),
            agent_name: agent.name.clone(),
            agent_command: agent.command.clone(),
            agent_env: agent.env.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawTimestamp {
    Number(f64),
    Text(String),
}

#[derive(Debug, Deserialize)]
struct RawQuotaBucket {
    id: String,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    window: Option<String>,
    #[serde(default)]
    models: Vec<String>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    used: Option<f64>,
    #[serde(default)]
    remaining: Option<f64>,
    #[serde(default)]
    limit: Option<f64>,
    #[serde(default, alias = "usedPercent")]
    used_percent: Option<f64>,
    #[serde(default, alias = "remainingPercent")]
    remaining_percent: Option<f64>,
    #[serde(default, alias = "resetsAt")]
    resets_at: Option<RawTimestamp>,
    #[serde(default)]
    primary: bool,
    #[serde(default, alias = "displayMode")]
    display_mode: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RawQuotaOutput {
    #[serde(default, alias = "schemaVersion")]
    schema_version: Option<u32>,
    #[serde(default)]
    status: Option<String>,
    #[serde(default, alias = "displayMode")]
    display_mode: Option<String>,
    #[serde(default)]
    plan: Option<String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default, alias = "fetchedAt")]
    fetched_at: Option<RawTimestamp>,
    #[serde(default)]
    buckets: Vec<RawQuotaBucket>,
    #[serde(default)]
    extra: Option<Value>,
}

pub fn unconfigured_snapshot(agent: &AgentDefinition) -> AgentQuotaSnapshot {
    AgentQuotaSnapshot {
        agent_id: agent.id.clone(),
        agent_name: agent.name.clone(),
        configured: false,
        status: QuotaStatus::Unconfigured,
        plan: None,
        account: None,
        summary: None,
        message: None,
        buckets: Vec::new(),
        extra: None,
        fetched_at: None,
        cached: false,
        stale: false,
        duration_ms: None,
        error: None,
        error_kind: None,
    }
}

fn error_snapshot(
    ctx: &QuotaQueryContext,
    status: QuotaStatus,
    error_kind: QuotaErrorKind,
    message: String,
    duration_ms: u64,
) -> AgentQuotaSnapshot {
    AgentQuotaSnapshot {
        agent_id: ctx.agent_id.clone(),
        agent_name: ctx.agent_name.clone(),
        configured: true,
        status,
        plan: None,
        account: None,
        summary: None,
        message: Some(message.clone()),
        buckets: Vec::new(),
        extra: None,
        fetched_at: None,
        cached: false,
        stale: false,
        duration_ms: Some(duration_ms),
        error: Some(message),
        error_kind: Some(error_kind),
    }
}

fn finite_opt(v: Option<f64>) -> Option<f64> {
    v.filter(|x| x.is_finite())
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn non_empty_trimmed(s: Option<String>) -> Option<String> {
    s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

fn parse_raw_status(raw: &str) -> Option<QuotaStatus> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ok" => Some(QuotaStatus::Ok),
        "warning" | "warn" => Some(QuotaStatus::Warning),
        "exhausted" | "depleted" | "limit_reached" => Some(QuotaStatus::Exhausted),
        "auth_required" | "unauthenticated" | "unauthorized" => Some(QuotaStatus::AuthRequired),
        "error" | "failed" => Some(QuotaStatus::Error),
        _ => None,
    }
}

fn parse_raw_display_mode(raw: &str) -> Option<QuotaDisplayMode> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "remaining" => Some(QuotaDisplayMode::Remaining),
        "used" => Some(QuotaDisplayMode::Used),
        _ => None,
    }
}

fn normalize_timestamp(ts: Option<RawTimestamp>) -> (Option<String>, Option<u64>) {
    match ts {
        None => (None, None),
        Some(RawTimestamp::Number(n)) => {
            if !n.is_finite() || n <= 0.0 {
                return (None, None);
            }
            let ms = if n < 10_000_000_000.0 {
                (n * 1000.0).round() as u64
            } else {
                n.round() as u64
            };
            (Some(format_epoch_ms_rfc3339(ms)), Some(ms))
        }
        Some(RawTimestamp::Text(raw)) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return (None, None);
            }
            if let Ok(num) = trimmed.parse::<f64>()
                && num.is_finite()
                && num > 0.0
            {
                let ms = if num < 10_000_000_000.0 {
                    (num * 1000.0).round() as u64
                } else {
                    num.round() as u64
                };
                return (Some(format_epoch_ms_rfc3339(ms)), Some(ms));
            }
            let ms = parse_rfc3339_to_epoch_ms(trimmed);
            (Some(trimmed.to_string()), ms)
        }
    }
}

/// Parse an RFC 3339 timestamp (e.g. `2026-12-02T22:00:00Z`, `2026-12-02T22:00:00.500+08:00`)
/// into Unix epoch milliseconds without external date/time dependencies.
pub fn parse_rfc3339_to_epoch_ms(input: &str) -> Option<u64> {
    let s = input.trim();
    let sep_pos = s.find(['T', 't', ' '])?;
    let (date_part, rest) = s.split_at(sep_pos);
    let time_and_tz = &rest[1..];

    let mut date_iter = date_part.split('-');
    let year: i64 = date_iter.next()?.parse().ok()?;
    let month: u32 = date_iter.next()?.parse().ok()?;
    let day: u32 = date_iter.next()?.parse().ok()?;
    if date_iter.next().is_some() {
        return None;
    }
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }

    let (time_part, tz_offset_secs): (&str, i64) =
        if let Some(stripped) = time_and_tz.strip_suffix(['Z', 'z']) {
            (stripped, 0)
        } else {
            let tz_idx = time_and_tz.rfind(['+', '-'])?;
            let (tp, tz) = time_and_tz.split_at(tz_idx);
            let sign: i64 = if tz.starts_with('-') { -1 } else { 1 };
            let tz_digits = &tz[1..];
            let (tz_h, tz_m): (i64, i64) = if let Some((h, m)) = tz_digits.split_once(':') {
                (h.parse().ok()?, m.parse().ok()?)
            } else if tz_digits.len() == 4 {
                (tz_digits[..2].parse().ok()?, tz_digits[2..].parse().ok()?)
            } else {
                return None;
            };
            if !(0..=23).contains(&tz_h) || !(0..=59).contains(&tz_m) {
                return None;
            }
            (tp, sign * (tz_h * 3600 + tz_m * 60))
        };

    let (hms_part, frac_ms): (&str, i64) = match time_part.split_once('.') {
        Some((hms, frac)) => {
            if frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let mut ms_str = String::with_capacity(3);
            for ch in frac.chars().take(3) {
                ms_str.push(ch);
            }
            while ms_str.len() < 3 {
                ms_str.push('0');
            }
            (hms, ms_str.parse().ok()?)
        }
        None => (time_part, 0),
    };

    let mut hms_iter = hms_part.split(':');
    let hour: i64 = hms_iter.next()?.parse().ok()?;
    let minute: i64 = hms_iter.next()?.parse().ok()?;
    let second: i64 = hms_iter.next()?.parse().ok()?;
    if hms_iter.next().is_some() {
        return None;
    }
    if !(0..=23).contains(&hour) || !(0..=59).contains(&minute) || !(0..=60).contains(&second) {
        return None;
    }

    let days = days_from_civil(year, month, day)?;
    let total_secs = days
        .checked_mul(86_400)?
        .checked_add(hour * 3600 + minute * 60 + second)?
        .checked_sub(tz_offset_secs)?;
    if total_secs < 0 {
        return None;
    }
    let total_ms = total_secs.checked_mul(1000)?.checked_add(frac_ms)?;
    u64::try_from(total_ms).ok()
}

/// Howard Hinnant's civil-to-days algorithm (days since 1970-01-01).
fn days_from_civil(year: i64, month: u32, day: u32) -> Option<i64> {
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
            if leap { 29 } else { 28 }
        }
        _ => return None,
    };
    if day == 0 || day > max_day {
        return None;
    }
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month as u64;
    let d = day as u64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe as i64 - 719_468)
}

/// Format Unix epoch milliseconds as UTC RFC 3339 (`YYYY-MM-DDTHH:MM:SSZ`).
pub fn format_epoch_ms_rfc3339(epoch_ms: u64) -> String {
    let total_secs = (epoch_ms / 1000) as i64;
    let days = total_secs.div_euclid(86_400);
    let secs_of_day = total_secs.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    // Howard Hinnant's days-to-civil algorithm
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if month <= 2 { 1 } else { 0 };

    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn normalize_bucket(
    raw: RawQuotaBucket,
    default_display_mode: QuotaDisplayMode,
) -> Result<Option<QuotaBucket>, String> {
    let id = raw.id.trim().to_string();
    if id.is_empty() {
        return Ok(None);
    }
    let display_mode = match raw.display_mode.as_deref() {
        Some(m) if !m.trim().is_empty() => parse_raw_display_mode(m).ok_or_else(|| {
            format!(
                "Invalid quota display_mode '{m}' for bucket '{id}' (expected remaining/used)"
            )
        })?,
        _ => default_display_mode,
    };
    let label = non_empty_trimmed(raw.label).unwrap_or_else(|| id.clone());
    let window = non_empty_trimmed(raw.window);
    let models: Vec<String> = raw
        .models
        .into_iter()
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect();
    let unit = non_empty_trimmed(raw.unit).unwrap_or_else(|| "percent".to_string());

    let mut used = finite_opt(raw.used).map(|v| v.max(0.0));
    let mut remaining = finite_opt(raw.remaining).map(|v| v.max(0.0));
    let limit = finite_opt(raw.limit).map(|v| v.max(0.0));
    let mut used_percent = finite_opt(raw.used_percent).map(|v| v.clamp(0.0, 100.0));
    let mut remaining_percent = finite_opt(raw.remaining_percent).map(|v| v.clamp(0.0, 100.0));

    // Derive missing absolute numbers when limit is provided.
    if let Some(lim) = limit {
        if used.is_none()
            && let Some(rem) = remaining
        {
            used = Some((lim - rem).max(0.0));
        } else if remaining.is_none()
            && let Some(u) = used
        {
            remaining = Some((lim - u).max(0.0));
        }

        if lim > 0.0 {
            if used_percent.is_none()
                && let Some(u) = used
            {
                used_percent = Some(((u / lim) * 100.0).clamp(0.0, 100.0));
            }
            if remaining_percent.is_none()
                && let Some(rem) = remaining
            {
                remaining_percent = Some(((rem / lim) * 100.0).clamp(0.0, 100.0));
            }
        }
    }

    // Derive missing complement percentage.
    if used_percent.is_none()
        && let Some(rp) = remaining_percent
    {
        used_percent = Some((100.0 - rp).clamp(0.0, 100.0));
    } else if remaining_percent.is_none()
        && let Some(up) = used_percent
    {
        remaining_percent = Some((100.0 - up).clamp(0.0, 100.0));
    }

    // Round percentages to 2 decimal places for clean serialization.
    used_percent = used_percent.map(round2);
    remaining_percent = remaining_percent.map(round2);

    let (resets_at, resets_at_ms) = normalize_timestamp(raw.resets_at);

    Ok(Some(QuotaBucket {
        id,
        label,
        window,
        models,
        unit,
        used,
        remaining,
        limit,
        used_percent,
        remaining_percent,
        resets_at,
        resets_at_ms,
        primary: raw.primary,
        display_mode,
    }))
}

fn derive_status_from_buckets(buckets: &[QuotaBucket]) -> QuotaStatus {
    if buckets.is_empty() {
        return QuotaStatus::Ok;
    }
    let has_primary = buckets.iter().any(|b| b.primary);
    let mut worst = QuotaStatus::Ok;

    for b in buckets.iter().filter(|b| !has_primary || b.primary) {
        let is_exhausted = b
            .remaining_percent
            .map(|p| p <= 0.0)
            .unwrap_or(false)
            || matches!((b.remaining, b.limit), (Some(rem), Some(lim)) if lim > 0.0 && rem <= 0.0);
        if is_exhausted {
            return QuotaStatus::Exhausted;
        }
        let is_warning = b
            .remaining_percent
            .map(|p| p <= WARNING_REMAINING_THRESHOLD_PERCENT)
            .unwrap_or(false);
        if is_warning {
            worst = QuotaStatus::Warning;
        }
    }

    worst
}

fn format_compact_number(val: f64) -> String {
    if (val - val.round()).abs() < 1e-6 {
        format!("{}", val.round() as i64)
    } else {
        let s = format!("{val:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

fn format_bucket_brief(b: &QuotaBucket) -> String {
    let unit_lower = b.unit.to_ascii_lowercase();
    if b.display_mode == QuotaDisplayMode::Used {
        if unit_lower != "percent"
            && let (Some(used), Some(lim)) = (b.used, b.limit)
        {
            if unit_lower == "usd" || unit_lower == "$" {
                return format!(
                    "{}: ${}/${} 已用",
                    b.label,
                    format_compact_number(used),
                    format_compact_number(lim)
                );
            }
            return format!(
                "{}: {}/{} {} 已用",
                b.label,
                format_compact_number(used),
                format_compact_number(lim),
                b.unit
            );
        }
        if let Some(up) = b.used_percent {
            return format!("{}: {}% 已用", b.label, format_compact_number(up));
        }
        if let Some(used) = b.used {
            if unit_lower == "usd" || unit_lower == "$" {
                return format!("{}: ${} 已用", b.label, format_compact_number(used));
            }
            return format!("{}: {} {} 已用", b.label, format_compact_number(used), b.unit);
        }
        return b.label.clone();
    }

    if unit_lower != "percent"
        && let (Some(rem), Some(lim)) = (b.remaining, b.limit)
    {
        if unit_lower == "usd" || unit_lower == "$" {
            return format!(
                "{}: ${}/${}",
                b.label,
                format_compact_number(rem),
                format_compact_number(lim)
            );
        }
        return format!(
            "{}: {}/{} {}",
            b.label,
            format_compact_number(rem),
            format_compact_number(lim),
            b.unit
        );
    }
    if let Some(rp) = b.remaining_percent {
        return format!("{}: {}% 剩余", b.label, format_compact_number(rp));
    }
    if let Some(rem) = b.remaining {
        if unit_lower == "usd" || unit_lower == "$" {
            return format!("{}: ${}", b.label, format_compact_number(rem));
        }
        return format!("{}: {} {}", b.label, format_compact_number(rem), b.unit);
    }
    b.label.clone()
}

fn generate_summary(buckets: &[QuotaBucket]) -> Option<String> {
    if buckets.is_empty() {
        return None;
    }
    let mut ordered: Vec<&QuotaBucket> = buckets.iter().filter(|b| b.primary).collect();
    for b in buckets {
        if !b.primary {
            ordered.push(b);
        }
    }
    let parts: Vec<String> = ordered.into_iter().take(2).map(format_bucket_brief).collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" · "))
    }
}

fn normalize_raw_output(
    ctx: &QuotaQueryContext,
    raw: RawQuotaOutput,
    duration_ms: u64,
    exited_nonzero: bool,
) -> Result<AgentQuotaSnapshot, String> {
    if let Some(ver) = raw.schema_version
        && ver != 1
    {
        return Err(format!(
            "Unsupported quota schema_version '{ver}' (expected 1)"
        ));
    }

    let default_display_mode = match raw.display_mode.as_deref() {
        Some(m) if !m.trim().is_empty() => parse_raw_display_mode(m).ok_or_else(|| {
            format!("Invalid quota display_mode '{m}' (expected remaining/used)")
        })?,
        _ => QuotaDisplayMode::Remaining,
    };

    let mut buckets = Vec::with_capacity(raw.buckets.len());
    for raw_bucket in raw.buckets {
        if let Some(bucket) = normalize_bucket(raw_bucket, default_display_mode)? {
            buckets.push(bucket);
        }
    }

    let explicit_status = match raw.status.as_deref() {
        Some(s) if !s.trim().is_empty() => match parse_raw_status(s) {
            Some(parsed) => Some(parsed),
            None => {
                return Err(format!(
                    "Invalid quota status '{s}' (expected ok/warning/exhausted/auth_required/error)"
                ));
            }
        },
        _ => None,
    };

    let status = match explicit_status {
        Some(s) => s,
        None if exited_nonzero => QuotaStatus::Error,
        None => derive_status_from_buckets(&buckets),
    };

    let (_, parsed_fetched_at) = normalize_timestamp(raw.fetched_at);
    let fetched_at = if matches!(status, QuotaStatus::Ok | QuotaStatus::Warning | QuotaStatus::Exhausted) {
        Some(parsed_fetched_at.unwrap_or_else(now_millis))
    } else {
        parsed_fetched_at
    };

    let plan = non_empty_trimmed(raw.plan);
    let account = non_empty_trimmed(raw.account);
    let message = non_empty_trimmed(raw.message);
    let summary = non_empty_trimmed(raw.summary).or_else(|| generate_summary(&buckets));

    let (error, error_kind) = match status {
        QuotaStatus::AuthRequired => (
            Some(
                message
                    .clone()
                    .unwrap_or_else(|| "Authentication required to query agent quota".to_string()),
            ),
            Some(QuotaErrorKind::AuthRequired),
        ),
        QuotaStatus::Error => (
            Some(
                message
                    .clone()
                    .unwrap_or_else(|| "Quota command reported error status".to_string()),
            ),
            Some(if exited_nonzero {
                QuotaErrorKind::CommandFailed
            } else {
                QuotaErrorKind::Unknown
            }),
        ),
        _ => (None, None),
    };

    Ok(AgentQuotaSnapshot {
        agent_id: ctx.agent_id.clone(),
        agent_name: ctx.agent_name.clone(),
        configured: true,
        status,
        plan,
        account,
        summary,
        message,
        buckets,
        extra: raw.extra,
        fetched_at,
        cached: false,
        stale: false,
        duration_ms: Some(duration_ms),
        error,
        error_kind,
    })
}

async fn read_bounded_stdout<R: tokio::io::AsyncRead + Unpin>(
    mut reader: R,
    max_bytes: usize,
) -> std::io::Result<(Vec<u8>, bool)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let n = reader.read(&mut chunk).await?;
        if n == 0 {
            return Ok((buf, false));
        }
        if buf.len() + n > max_bytes {
            return Ok((buf, true));
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

async fn read_bounded_stderr<R: tokio::io::AsyncRead + Unpin>(mut reader: R) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    let mut total_read = 0usize;
    loop {
        match reader.read(&mut chunk).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                total_read += n;
                if total_read <= MAX_QUOTA_STDERR_READ_BYTES {
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.len() > MAX_QUOTA_STDERR_KEEP_BYTES {
                        let drop_len = buf.len() - MAX_QUOTA_STDERR_KEEP_BYTES;
                        buf.drain(..drop_len);
                    }
                }
            }
        }
    }
    String::from_utf8_lossy(&buf).trim().to_string()
}

/// Stateless runner that executes an external quota query command and normalizes its output.
pub struct QuotaRunner;

impl QuotaRunner {
    pub async fn execute(
        ctx: &QuotaQueryContext,
        quota: &AgentQuotaConfig,
    ) -> AgentQuotaSnapshot {
        let started = Instant::now();
        let timeout_ms = quota.effective_timeout_ms();

        let Some(resolved_cmd) = resolve_executable_in_path(&quota.command) else {
            return error_snapshot(
                ctx,
                QuotaStatus::Error,
                QuotaErrorKind::CommandNotFound,
                format!(
                    "Quota executable '{}' not found in PATH for agent '{}'",
                    quota.command, ctx.agent_id
                ),
                started.elapsed().as_millis() as u64,
            );
        };

        let mut env = discover_system_proxy_env();
        for (k, v) in &ctx.agent_env {
            env.insert(k.clone(), v.clone());
        }
        for (k, v) in &quota.env {
            env.insert(k.clone(), v.clone());
        }
        env.insert("HMUX_AGENT_ID".to_string(), ctx.agent_id.clone());
        env.insert("HMUX_AGENT_NAME".to_string(), ctx.agent_name.clone());
        env.insert("HMUX_AGENT_COMMAND".to_string(), ctx.agent_command.clone());
        env.insert("HMUX_QUOTA_SCHEMA_VERSION".to_string(), "1".to_string());

        let mut cmd = Command::new(&resolved_cmd);
        cmd.args(&quota.args)
            .envs(&env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        #[cfg(unix)]
        {
            cmd.process_group(0);
        }

        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(err) => {
                let kind = if err.kind() == std::io::ErrorKind::NotFound {
                    QuotaErrorKind::CommandNotFound
                } else {
                    QuotaErrorKind::CommandFailed
                };
                return error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    kind,
                    format!("Failed to spawn quota command '{}': {err}", quota.command),
                    started.elapsed().as_millis() as u64,
                );
            }
        };

        let pid = child.id();
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                return error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    QuotaErrorKind::Unknown,
                    "Failed to capture stdout from quota command".to_string(),
                    started.elapsed().as_millis() as u64,
                );
            }
        };
        let stderr = match child.stderr.take() {
            Some(s) => s,
            None => {
                return error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    QuotaErrorKind::Unknown,
                    "Failed to capture stderr from quota command".to_string(),
                    started.elapsed().as_millis() as u64,
                );
            }
        };

        let child_arc = Arc::new(Mutex::new(child));
        let child_wait = Arc::clone(&child_arc);

        let run_future = async move {
            let stdout_task = tokio::spawn(read_bounded_stdout(stdout, MAX_QUOTA_STDOUT_BYTES));
            let stderr_task = tokio::spawn(read_bounded_stderr(stderr));

            let stdout_res = stdout_task.await;
            let (stdout_bytes, overflowed) = match stdout_res {
                Ok(Ok(pair)) => pair,
                Ok(Err(e)) => return Err(format!("Failed to read quota stdout: {e}")),
                Err(e) => return Err(format!("Quota stdout reader failed: {e}")),
            };
            if overflowed {
                return Ok((stdout_bytes, String::new(), None, true));
            }

            let status = {
                let mut guard = child_wait.lock().await;
                guard
                    .wait()
                    .await
                    .map_err(|e| format!("Failed waiting for quota command: {e}"))?
            };
            let stderr_text = stderr_task.await.unwrap_or_default();
            Ok((stdout_bytes, stderr_text, Some(status), false))
        };

        let timed = tokio::time::timeout(Duration::from_millis(timeout_ms), run_future).await;
        let duration_ms = started.elapsed().as_millis() as u64;

        let (stdout_bytes, stderr_text, exit_status, overflowed) = match timed {
            Err(_) => {
                terminate_process_tree(pid, Some(child_arc)).await;
                return error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    QuotaErrorKind::Timeout,
                    format!(
                        "Quota command '{}' timed out after {}ms",
                        quota.command, timeout_ms
                    ),
                    duration_ms,
                );
            }
            Ok(Err(err_msg)) => {
                terminate_process_tree(pid, Some(child_arc)).await;
                return error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    QuotaErrorKind::CommandFailed,
                    err_msg,
                    duration_ms,
                );
            }
            Ok(Ok(tuple)) => tuple,
        };

        if overflowed {
            terminate_process_tree(pid, Some(child_arc)).await;
            return error_snapshot(
                ctx,
                QuotaStatus::Error,
                QuotaErrorKind::InvalidOutput,
                format!(
                    "Quota command '{}' stdout exceeded {} bytes limit",
                    quota.command, MAX_QUOTA_STDOUT_BYTES
                ),
                duration_ms,
            );
        }

        let stdout_text = String::from_utf8_lossy(&stdout_bytes).trim().to_string();
        let exited_ok = exit_status.map(|s| s.success()).unwrap_or(false);

        if exited_ok {
            if stdout_text.is_empty() {
                return error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    QuotaErrorKind::InvalidOutput,
                    format!("Quota command '{}' produced empty stdout", quota.command),
                    duration_ms,
                );
            }
            match serde_json::from_str::<RawQuotaOutput>(&stdout_text) {
                Ok(raw) => match normalize_raw_output(ctx, raw, duration_ms, false) {
                    Ok(snap) => snap,
                    Err(err_msg) => error_snapshot(
                        ctx,
                        QuotaStatus::Error,
                        QuotaErrorKind::InvalidOutput,
                        err_msg,
                        duration_ms,
                    ),
                },
                Err(err) => error_snapshot(
                    ctx,
                    QuotaStatus::Error,
                    QuotaErrorKind::InvalidOutput,
                    format!("Failed to parse quota JSON output: {err}"),
                    duration_ms,
                ),
            }
        } else {
            // Even on non-zero exit, allow structured error JSON on stdout (e.g. auth_required).
            if !stdout_text.is_empty()
                && let Ok(raw) = serde_json::from_str::<RawQuotaOutput>(&stdout_text)
                && (raw.status.is_some() || raw.message.is_some())
                && let Ok(snap) = normalize_raw_output(ctx, raw, duration_ms, true)
            {
                return snap;
            }

            let code_desc = exit_status
                .and_then(|s| s.code())
                .map(|c| format!("exit code {c}"))
                .unwrap_or_else(|| "terminated by signal".to_string());
            let detail = if stderr_text.is_empty() {
                format!("Quota command '{}' failed ({code_desc})", quota.command)
            } else {
                let snippet: String = stderr_text.chars().take(500).collect();
                format!(
                    "Quota command '{}' failed ({code_desc}): {snippet}",
                    quota.command
                )
            };
            error_snapshot(
                ctx,
                QuotaStatus::Error,
                QuotaErrorKind::CommandFailed,
                detail,
                duration_ms,
            )
        }
    }
}

struct QuotaCacheEntry {
    last_good: Option<AgentQuotaSnapshot>,
    last_result: Option<AgentQuotaSnapshot>,
    expires_at: Instant,
    dirty: bool,
    in_flight: Option<watch::Receiver<Option<AgentQuotaSnapshot>>>,
}

impl Default for QuotaCacheEntry {
    fn default() -> Self {
        Self {
            last_good: None,
            last_result: None,
            expires_at: Instant::now(),
            dirty: true,
            in_flight: None,
        }
    }
}

fn is_good_status(status: QuotaStatus) -> bool {
    matches!(
        status,
        QuotaStatus::Ok | QuotaStatus::Warning | QuotaStatus::Exhausted
    )
}

/// Manages per-agent quota TTL cache, singleflight deduplication, stale-while-error fallback,
/// and bounded concurrency for external quota commands.
pub struct QuotaManager {
    entries: Arc<Mutex<HashMap<String, QuotaCacheEntry>>>,
    semaphore: Arc<Semaphore>,
}

impl Default for QuotaManager {
    fn default() -> Self {
        Self::new()
    }
}

impl QuotaManager {
    pub fn new() -> Self {
        Self {
            entries: Arc::new(Mutex::new(HashMap::new())),
            semaphore: Arc::new(Semaphore::new(MAX_CONCURRENT_QUOTA_COMMANDS)),
        }
    }

    /// Mark an agent's cached quota as dirty (e.g. after a prompt turn completes) without
    /// discarding `last_good` or triggering an immediate background fetch.
    pub async fn mark_dirty(&self, agent_id: &str) {
        let mut entries = self.entries.lock().await;
        if let Some(entry) = entries.get_mut(agent_id) {
            entry.dirty = true;
        }
    }

    /// Completely clear cache state for an agent (e.g. after config update or deletion).
    pub async fn invalidate(&self, agent_id: &str) {
        let mut entries = self.entries.lock().await;
        entries.remove(agent_id);
    }

    /// Execute a draft quota config without reading/writing cache.
    pub async fn test_draft(
        &self,
        ctx: &QuotaQueryContext,
        quota: &AgentQuotaConfig,
    ) -> AgentQuotaSnapshot {
        let _permit = self.semaphore.acquire().await.ok();
        QuotaRunner::execute(ctx, quota).await
    }

    /// Query a single agent's quota. Returns `(snapshot, refreshed)` where `refreshed` is `true`
    /// only for the leader call that actually executed the external command.
    pub async fn query_agent(
        &self,
        agent: &AgentDefinition,
        refresh: bool,
    ) -> (AgentQuotaSnapshot, bool) {
        let Some(quota_cfg) = agent.quota.as_ref() else {
            return (unconfigured_snapshot(agent), false);
        };

        let mut wait_rx: Option<watch::Receiver<Option<AgentQuotaSnapshot>>> = None;
        let mut leader_tx: Option<watch::Sender<Option<AgentQuotaSnapshot>>> = None;

        {
            let mut entries = self.entries.lock().await;
            let entry = entries.entry(agent.id.clone()).or_default();
            let now = Instant::now();

            if !refresh
                && !entry.dirty
                && now < entry.expires_at
                && let Some(ref cached) = entry.last_result
            {
                let mut snap = cached.clone();
                snap.agent_name = agent.name.clone();
                snap.cached = true;
                return (snap, false);
            }

            if let Some(ref existing_rx) = entry.in_flight {
                wait_rx = Some(existing_rx.clone());
            } else {
                let (tx, rx) = watch::channel(None);
                entry.in_flight = Some(rx);
                leader_tx = Some(tx);
            }
        }

        // Wait on existing in-flight leader (singleflight deduplication).
        if let Some(mut rx) = wait_rx {
            loop {
                if let Some(snap) = rx.borrow().clone() {
                    let mut out = snap;
                    out.cached = true;
                    return (out, false);
                }
                if rx.changed().await.is_err() {
                    // Leader dropped unexpectedly; retry fresh once.
                    break;
                }
            }
            // Fall through to execute directly if leader vanished.
            let _permit = self.semaphore.acquire().await.ok();
            let ctx = QuotaQueryContext::from(agent);
            let fresh = QuotaRunner::execute(&ctx, quota_cfg).await;
            return (fresh, true);
        }

        // We are the singleflight leader. Use a drop guard so cancellation cleans up `in_flight`.
        struct InFlightGuard {
            entries: Arc<Mutex<HashMap<String, QuotaCacheEntry>>>,
            agent_id: String,
            armed: bool,
        }
        impl Drop for InFlightGuard {
            fn drop(&mut self) {
                if self.armed {
                    let entries = Arc::clone(&self.entries);
                    let agent_id = self.agent_id.clone();
                    tokio::spawn(async move {
                        let mut guard = entries.lock().await;
                        if let Some(e) = guard.get_mut(&agent_id) {
                            e.in_flight = None;
                        }
                    });
                }
            }
        }

        let mut guard = InFlightGuard {
            entries: Arc::clone(&self.entries),
            agent_id: agent.id.clone(),
            armed: true,
        };

        let ctx = QuotaQueryContext::from(agent);
        let fresh = {
            let _permit = self.semaphore.acquire().await.ok();
            QuotaRunner::execute(&ctx, quota_cfg).await
        };

        let final_snapshot = {
            let mut entries = self.entries.lock().await;
            let entry = entries.entry(agent.id.clone()).or_default();
            entry.in_flight = None;
            entry.dirty = false;
            guard.armed = false;

            let ttl_secs = quota_cfg.effective_cache_ttl_secs();
            if is_good_status(fresh.status) {
                entry.last_good = Some(fresh.clone());
                entry.last_result = Some(fresh.clone());
                entry.expires_at = Instant::now() + Duration::from_secs(ttl_secs);
                fresh
            } else {
                // Error or AuthRequired: fall back to last_good if available, marking stale=true.
                let fallback = if let Some(ref good) = entry.last_good {
                    let mut stale_snap = good.clone();
                    stale_snap.agent_name = agent.name.clone();
                    stale_snap.cached = true;
                    stale_snap.stale = true;
                    stale_snap.duration_ms = fresh.duration_ms;
                    stale_snap.error = fresh.error.clone();
                    stale_snap.error_kind = fresh.error_kind;
                    if fresh.status == QuotaStatus::AuthRequired {
                        stale_snap.status = QuotaStatus::AuthRequired;
                        stale_snap.message = fresh.message.clone();
                    }
                    stale_snap
                } else {
                    fresh
                };
                let cooldown = ttl_secs.min(ERROR_CACHE_COOLDOWN_SECS);
                entry.last_result = Some(fallback.clone());
                entry.expires_at = Instant::now() + Duration::from_secs(cooldown);
                fallback
            }
        };

        if let Some(tx) = leader_tx {
            let _ = tx.send(Some(final_snapshot.clone()));
        }

        (final_snapshot, true)
    }

    /// Concurrently query multiple agents while preserving input order.
    pub async fn query_agents(
        &self,
        agents: &[AgentDefinition],
        refresh: bool,
    ) -> Vec<(AgentQuotaSnapshot, bool)> {
        let futs = agents.iter().map(|agent| self.query_agent(agent, refresh));
        futures::future::join_all(futs).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_roundtrip_and_timezone_offsets() {
        let utc = parse_rfc3339_to_epoch_ms("2026-12-02T22:00:00Z").unwrap();
        assert_eq!(format_epoch_ms_rfc3339(utc), "2026-12-02T22:00:00Z");

        let plus8 = parse_rfc3339_to_epoch_ms("2026-12-03T06:00:00+08:00").unwrap();
        assert_eq!(plus8, utc);

        let with_ms = parse_rfc3339_to_epoch_ms("2026-12-02T22:00:00.250Z").unwrap();
        assert_eq!(with_ms, utc + 250);

        // Leap day 2024-02-29 is valid, 2025-02-29 is invalid.
        assert!(parse_rfc3339_to_epoch_ms("2024-02-29T00:00:00Z").is_some());
        assert!(parse_rfc3339_to_epoch_ms("2025-02-29T00:00:00Z").is_none());
    }

    #[test]
    fn bucket_normalization_auto_computes_percentages_and_status() {
        let ctx = QuotaQueryContext {
            agent_id: "claude".to_string(),
            agent_name: "Claude Code".to_string(),
            agent_command: "claude-acp".to_string(),
            agent_env: HashMap::new(),
        };

        let raw: RawQuotaOutput = serde_json::from_str(
            r#"{
                "plan": "Max 20x",
                "buckets": [
                    { "id": "5h", "label": "5h Window", "used_percent": 85.0, "primary": true, "resets_at": "2026-12-02T22:00:00Z" },
                    { "id": "credits", "label": "Extra", "unit": "usd", "used": 12.5, "limit": 50.0 }
                ]
            }"#,
        )
        .unwrap();

        let snap = normalize_raw_output(&ctx, raw, 42, false).unwrap();
        assert_eq!(snap.status, QuotaStatus::Warning);
        assert_eq!(snap.buckets.len(), 2);
        assert_eq!(snap.buckets[0].remaining_percent, Some(15.0));
        assert_eq!(snap.buckets[0].used_percent, Some(85.0));
        assert!(snap.buckets[0].resets_at_ms.is_some());
        assert_eq!(snap.buckets[1].remaining, Some(37.5));
        assert_eq!(snap.buckets[1].remaining_percent, Some(75.0));
        assert_eq!(
            snap.summary.as_deref(),
            Some("5h Window: 15% 剩余 · Extra: $37.5/$50")
        );
    }

    #[test]
    fn status_derives_exhausted_when_primary_bucket_reaches_zero() {
        let ctx = QuotaQueryContext {
            agent_id: "codex".to_string(),
            agent_name: "Codex".to_string(),
            agent_command: "codex-acp".to_string(),
            agent_env: HashMap::new(),
        };

        let raw: RawQuotaOutput = serde_json::from_str(
            r#"{"buckets": [{"id": "daily", "remaining_percent": 0}]}"#,
        )
        .unwrap();
        let snap = normalize_raw_output(&ctx, raw, 10, false).unwrap();
        assert_eq!(snap.status, QuotaStatus::Exhausted);
    }

    #[test]
    fn used_display_mode_formats_summary_and_allows_bucket_override() {
        let ctx = QuotaQueryContext {
            agent_id: "qoder-cn".to_string(),
            agent_name: "Qoder CN".to_string(),
            agent_command: "qoderclicn".to_string(),
            agent_env: HashMap::new(),
        };

        let raw: RawQuotaOutput = serde_json::from_str(
            r#"{
                "display_mode": "used",
                "plan": "Pro",
                "buckets": [
                    { "id": "plan_credits", "label": "Plan Credits", "unit": "credits", "used": 0, "limit": 2000, "primary": true },
                    { "id": "addon_credits", "label": "Add-on Credits", "unit": "credits", "used": 75, "limit": 1200 },
                    { "id": "override_rem", "label": "Window", "remaining_percent": 60, "display_mode": "remaining" }
                ]
            }"#,
        )
        .unwrap();

        let snap = normalize_raw_output(&ctx, raw, 25, false).unwrap();
        assert_eq!(snap.status, QuotaStatus::Ok);
        assert_eq!(snap.buckets[0].display_mode, QuotaDisplayMode::Used);
        assert_eq!(snap.buckets[1].display_mode, QuotaDisplayMode::Used);
        assert_eq!(snap.buckets[2].display_mode, QuotaDisplayMode::Remaining);
        assert_eq!(
            snap.summary.as_deref(),
            Some("Plan Credits: 0/2000 credits 已用 · Add-on Credits: 75/1200 credits 已用")
        );
    }
}
