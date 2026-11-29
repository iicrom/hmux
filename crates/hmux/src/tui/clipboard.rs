use anyhow::{Context, Result, bail};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use std::io::Write;
use std::process::{Command, Stdio};

const OSC52_MAX_BYTES: usize = 74_994;

pub fn build_osc52_sequence(text: &str, in_tmux: bool) -> Option<String> {
    if text.is_empty() || text.len() > OSC52_MAX_BYTES {
        return None;
    }
    let encoded = STANDARD.encode(text.as_bytes());
    if in_tmux {
        Some(format!("\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\"))
    } else {
        Some(format!("\x1b]52;c;{encoded}\x07"))
    }
}

fn copy_native_clipboard(text: &str) -> Result<()> {
    #[cfg(target_os = "macos")]
    let candidates: [(&str, &[&str]); 1] = [("pbcopy", &[])];
    #[cfg(all(unix, not(target_os = "macos")))]
    let candidates: [(&str, &[&str]); 3] = [
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];
    #[cfg(not(unix))]
    let candidates: [(&str, &[&str]); 0] = [];

    for (cmd, args) in candidates {
        let Ok(mut child) = Command::new(cmd)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        if let Ok(status) = child.wait()
            && status.success()
        {
            return Ok(());
        }
    }
    bail!("No native clipboard utility succeeded")
}

pub fn copy_text(text: &str) -> Result<()> {
    if text.is_empty() {
        return Ok(());
    }

    let in_tmux = std::env::var_os("TMUX").is_some();
    let mut osc_ok = false;
    if let Some(seq) = build_osc52_sequence(text, in_tmux) {
        let mut stdout = std::io::stdout().lock();
        if stdout.write_all(seq.as_bytes()).is_ok() && stdout.flush().is_ok() {
            osc_ok = true;
        }
    }

    let native_ok = copy_native_clipboard(text).is_ok();
    if osc_ok || native_ok {
        Ok(())
    } else {
        bail!("Clipboard copy failed")
    }
}

pub fn open_external_url(url: &str) -> Result<()> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        bail!("Refusing to open non-HTTP(S) URL: {trimmed}");
    }

    #[cfg(target_os = "macos")]
    let opener = "open";
    #[cfg(all(unix, not(target_os = "macos")))]
    let opener = "xdg-open";
    #[cfg(not(unix))]
    let opener = "cmd";

    Command::new(opener)
        .arg(trimmed)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("Failed to spawn '{opener}' for URL"))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn osc52_plain_and_tmux_passthrough() {
        let plain = build_osc52_sequence("hello", false).unwrap();
        assert_eq!(plain, "\x1b]52;c;aGVsbG8=\x07");

        let tmux = build_osc52_sequence("hello", true).unwrap();
        assert_eq!(tmux, "\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x07\x1b\\");
    }

    #[test]
    fn osc52_skips_empty_or_oversized() {
        assert!(build_osc52_sequence("", false).is_none());
        let huge = "a".repeat(OSC52_MAX_BYTES + 1);
        assert!(build_osc52_sequence(&huge, true).is_none());
    }
}
