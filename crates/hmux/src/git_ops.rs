use crate::protocol::{
    FileChangeStatus, GitCommitDetailResponse, GitCommitFileSummary, GitCommitSummary,
    GitDiffDetailResponse, GitDiffScope, GitLogResponse, GitStatusFile, GitStatusResponse,
    now_millis,
};
use anyhow::{Context, Result, bail};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use tokio::process::Command;

pub const MAX_DIFF_BYTES: usize = 1024 * 1024;
pub const MAX_SNAPSHOT_BYTES: usize = 1024 * 1024;
pub const MAX_FILES_PER_DIFF: usize = 200;

const ZERO_OID_PREFIX: &str = "0000000000000000000000000000000000000000";

#[derive(Debug, Clone)]
pub struct ComputedFileChange {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileChangeStatus,
    pub additions: usize,
    pub deletions: usize,
    pub is_binary: bool,
    pub truncated: bool,
    pub unified_diff: String,
    pub snapshot_text: Option<String>,
    pub snapshot_truncated: bool,
}

struct TempFileGuard(PathBuf);

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn detect_language_for_path(path: &str) -> Option<String> {
    let lower = path.to_ascii_lowercase();
    let file_name = Path::new(&lower)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(&lower);
    match file_name {
        "dockerfile" => return Some("dockerfile".to_string()),
        "makefile" | "gnumakefile" => return Some("makefile".to_string()),
        "cargo.toml" | "cargo.lock" => return Some("toml".to_string()),
        ".gitignore" | ".env" => return Some("ini".to_string()),
        _ => {}
    }
    let ext = Path::new(&lower).extension().and_then(|s| s.to_str())?;
    let lang = match ext {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "jsx",
        "py" | "pyi" => "python",
        "go" => "go",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hpp" | "hh" => "cpp",
        "cs" => "csharp",
        "rb" => "ruby",
        "php" => "php",
        "sh" | "bash" | "zsh" => "bash",
        "sql" => "sql",
        "json" | "jsonc" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" | "svg" => "xml",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "less" => "less",
        "md" | "markdown" | "mdx" => "markdown",
        "lua" => "lua",
        "zig" => "zig",
        "graphql" | "gql" => "graphql",
        "proto" => "protobuf",
        "diff" | "patch" => "diff",
        _ => return None,
    };
    Some(lang.to_string())
}

pub fn is_likely_binary(bytes: &[u8]) -> bool {
    let check_len = bytes.len().min(8192);
    bytes[..check_len].contains(&0)
}

pub fn truncate_utf8_bytes(input: &str, max_bytes: usize) -> (String, bool) {
    if input.len() <= max_bytes {
        return (input.to_string(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !input.is_char_boundary(end) {
        end -= 1;
    }
    (input[..end].to_string(), true)
}

pub fn validate_repo_relative_path(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("File path cannot be empty");
    }
    if trimmed.contains('\0') {
        bail!("Invalid file path");
    }
    let normalized = trimmed.replace('\\', "/");
    let p = Path::new(&normalized);
    if p.is_absolute() {
        bail!("Path must be relative to repository root");
    }
    for comp in p.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                bail!("Path traversal is not allowed");
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(normalized)
}

pub fn validate_git_oid(oid: &str) -> Result<&str> {
    let trimmed = oid.trim();
    if trimmed.len() < 4
        || trimmed.len() > 64
        || !trimmed.bytes().all(|b| b.is_ascii_hexdigit())
    {
        bail!("Invalid git commit oid");
    }
    Ok(trimmed)
}

async fn run_git(repo_dir: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> Result<std::process::Output> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(repo_dir);
    cmd.args(args);
    cmd.env("GIT_OPTIONAL_LOCKS", "0");
    cmd.env("GIT_TERMINAL_PROMPT", "0");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output()
        .await
        .with_context(|| format!("Failed to spawn git {:?}", args))
}

pub async fn find_git_root(cwd: &Path) -> Option<PathBuf> {
    if !cwd.exists() {
        return None;
    }
    let out = run_git(cwd, &["rev-parse", "--show-toplevel"], &[]).await.ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        None
    } else {
        Some(PathBuf::from(text))
    }
}

/// Capture an immutable Git tree OID representing the entire working tree
/// (tracked + staged + non-ignored untracked files) using a temporary index file,
/// without mutating `.git/index` or user staging state.
pub async fn capture_workspace_tree(repo_root: &Path) -> Result<String> {
    let idx_path = std::env::temp_dir().join(format!("hmux-git-idx-{}", uuid::Uuid::new_v4()));
    let _guard = TempFileGuard(idx_path.clone());

    // Copy existing real index (if present) so git add -A only re-stats modified files.
    let git_index_out = run_git(repo_root, &["rev-parse", "--git-path", "index"], &[]).await?;
    if git_index_out.status.success() {
        let rel_or_abs = String::from_utf8_lossy(&git_index_out.stdout)
            .trim()
            .to_string();
        if !rel_or_abs.is_empty() {
            let src = {
                let p = PathBuf::from(&rel_or_abs);
                if p.is_absolute() {
                    p
                } else {
                    repo_root.join(p)
                }
            };
            if src.exists() {
                let _ = tokio::fs::copy(&src, &idx_path).await;
            }
        }
    }

    let idx_str = idx_path
        .to_str()
        .context("Non-UTF8 temp index path")?
        .to_string();
    let env = [("GIT_INDEX_FILE", idx_str.as_str())];

    let add_out = run_git(repo_root, &["add", "-A", "--", "."], &env).await?;
    if !add_out.status.success() {
        let stderr = String::from_utf8_lossy(&add_out.stderr);
        bail!("git add -A failed: {}", stderr.trim());
    }

    let tree_out = run_git(repo_root, &["write-tree"], &env).await?;
    if !tree_out.status.success() {
        let stderr = String::from_utf8_lossy(&tree_out.stderr);
        bail!("git write-tree failed: {}", stderr.trim());
    }

    let tree_oid = String::from_utf8_lossy(&tree_out.stdout).trim().to_string();
    if tree_oid.is_empty() {
        bail!("git write-tree returned empty OID");
    }
    Ok(tree_oid)
}

#[derive(Debug)]
struct RawDiffEntry {
    status: FileChangeStatus,
    old_path: Option<String>,
    path: String,
    after_oid: String,
}

fn parse_raw_diff_z(bytes: &[u8]) -> Vec<RawDiffEntry> {
    let mut entries = Vec::new();
    let parts: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut i = 0;
    while i < parts.len() {
        let header = parts[i];
        if header.is_empty() {
            i += 1;
            continue;
        }
        let header_str = String::from_utf8_lossy(header);
        if !header_str.starts_with(':') {
            i += 1;
            continue;
        }
        // Format: ":<old_mode> <new_mode> <old_oid> <new_oid> <status>"
        let fields: Vec<&str> = header_str[1..].split_whitespace().collect();
        if fields.len() < 5 {
            i += 1;
            continue;
        }
        let after_oid = fields[3].to_string();
        let status_code = fields[4];
        let first_char = status_code.chars().next().unwrap_or('M');
        if matches!(first_char, 'R' | 'C') {
            if i + 2 >= parts.len() {
                break;
            }
            let old_path = String::from_utf8_lossy(parts[i + 1]).into_owned();
            let new_path = String::from_utf8_lossy(parts[i + 2]).into_owned();
            entries.push(RawDiffEntry {
                status: if first_char == 'R' {
                    FileChangeStatus::Renamed
                } else {
                    FileChangeStatus::Added
                },
                old_path: Some(old_path),
                path: new_path,
                after_oid,
            });
            i += 3;
        } else {
            if i + 1 >= parts.len() {
                break;
            }
            let path = String::from_utf8_lossy(parts[i + 1]).into_owned();
            let status = match first_char {
                'A' => FileChangeStatus::Added,
                'D' => FileChangeStatus::Deleted,
                'U' => FileChangeStatus::Conflicted,
                _ => FileChangeStatus::Modified,
            };
            entries.push(RawDiffEntry {
                status,
                old_path: None,
                path,
                after_oid,
            });
            i += 2;
        }
    }
    entries
}

#[derive(Debug, Default, Clone, Copy)]
struct NumstatInfo {
    additions: usize,
    deletions: usize,
    is_binary: bool,
}

fn parse_numstat_z(bytes: &[u8]) -> HashMap<String, NumstatInfo> {
    let mut map = HashMap::new();
    let parts: Vec<&[u8]> = bytes.split(|&b| b == 0).collect();
    let mut i = 0;
    while i < parts.len() {
        let entry = parts[i];
        if entry.is_empty() {
            i += 1;
            continue;
        }
        let s = String::from_utf8_lossy(entry);
        let tab_fields: Vec<&str> = s.splitn(3, '\t').collect();
        if tab_fields.len() < 3 {
            i += 1;
            continue;
        }
        let is_binary = tab_fields[0] == "-" || tab_fields[1] == "-";
        let additions = tab_fields[0].parse::<usize>().unwrap_or(0);
        let deletions = tab_fields[1].parse::<usize>().unwrap_or(0);
        let info = NumstatInfo {
            additions,
            deletions,
            is_binary,
        };
        if tab_fields[2].is_empty() {
            // Rename format in -z numstat: "<add>\t<del>\t\0<old_path>\0<new_path>\0"
            if i + 2 < parts.len() {
                let new_path = String::from_utf8_lossy(parts[i + 2]).into_owned();
                map.insert(new_path, info);
                i += 3;
                continue;
            }
        } else {
            map.insert(tab_fields[2].to_string(), info);
        }
        i += 1;
    }
    map
}

fn count_diff_stats(unified_diff: &str) -> (usize, usize) {
    let mut additions = 0;
    let mut deletions = 0;
    for line in unified_diff.lines() {
        if line.starts_with("+++") || line.starts_with("---") || line.starts_with("@@") {
            continue;
        }
        if line.starts_with('+') {
            additions += 1;
        } else if line.starts_with('-') {
            deletions += 1;
        }
    }
    (additions, deletions)
}

async fn read_git_blob_text(repo_root: &Path, blob_oid: &str) -> (Option<String>, bool, bool) {
    if blob_oid.is_empty() || blob_oid.starts_with(ZERO_OID_PREFIX) {
        return (None, false, false);
    }
    let out = match run_git(repo_root, &["cat-file", "-p", blob_oid], &[]).await {
        Ok(o) if o.status.success() => o,
        _ => return (None, false, false),
    };
    if is_likely_binary(&out.stdout) {
        return (None, true, false);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let (capped, truncated) = truncate_utf8_bytes(&text, MAX_SNAPSHOT_BYTES);
    (Some(capped), false, truncated)
}

/// Compute exact file changes, unified diffs, and after-turn file snapshots between two Git tree OIDs.
pub async fn diff_trees(
    repo_root: &Path,
    before_tree: &str,
    after_tree: &str,
) -> Result<Vec<ComputedFileChange>> {
    if before_tree == after_tree {
        return Ok(Vec::new());
    }

    let raw_out = run_git(
        repo_root,
        &["diff-tree", "-r", "-M", "--raw", "-z", before_tree, after_tree],
        &[],
    )
    .await?;
    if !raw_out.status.success() {
        let stderr = String::from_utf8_lossy(&raw_out.stderr);
        bail!("git diff-tree --raw failed: {}", stderr.trim());
    }

    let numstat_out = run_git(
        repo_root,
        &[
            "diff-tree",
            "-r",
            "-M",
            "--numstat",
            "-z",
            before_tree,
            after_tree,
        ],
        &[],
    )
    .await?;
    let numstats = if numstat_out.status.success() {
        parse_numstat_z(&numstat_out.stdout)
    } else {
        HashMap::new()
    };

    let raw_entries = parse_raw_diff_z(&raw_out.stdout);
    let mut results = Vec::with_capacity(raw_entries.len().min(MAX_FILES_PER_DIFF));

    for entry in raw_entries.into_iter().take(MAX_FILES_PER_DIFF) {
        let stat = numstats.get(&entry.path).copied().unwrap_or_default();
        let mut is_binary = stat.is_binary;
        let mut diff_args: Vec<&str> = vec![
            "diff",
            "--no-ext-diff",
            "-M",
            "-U3",
            "--no-color",
            before_tree,
            after_tree,
            "--",
        ];
        if let Some(old_p) = entry.old_path.as_deref() {
            diff_args.push(old_p);
        }
        diff_args.push(&entry.path);

        let diff_out = run_git(repo_root, &diff_args, &[]).await?;
        let raw_diff = String::from_utf8_lossy(&diff_out.stdout);
        if raw_diff.contains("Binary files ") && raw_diff.contains(" differ") {
            is_binary = true;
        }

        let (unified_diff, truncated) = if is_binary {
            (String::new(), false)
        } else {
            truncate_utf8_bytes(&raw_diff, MAX_DIFF_BYTES)
        };

        let (snapshot_text, blob_binary, snapshot_truncated) =
            if is_binary || entry.status == FileChangeStatus::Deleted {
                (None, is_binary, false)
            } else {
                read_git_blob_text(repo_root, &entry.after_oid).await
            };
        is_binary = is_binary || blob_binary;

        let (additions, deletions) = if stat.additions > 0 || stat.deletions > 0 || is_binary {
            (stat.additions, stat.deletions)
        } else {
            count_diff_stats(&unified_diff)
        };

        results.push(ComputedFileChange {
            path: entry.path,
            old_path: entry.old_path,
            status: entry.status,
            additions,
            deletions,
            is_binary,
            truncated,
            unified_diff: if is_binary { String::new() } else { unified_diff },
            snapshot_text: if is_binary { None } else { snapshot_text },
            snapshot_truncated,
        });
    }

    Ok(results)
}

fn map_porcelain_char(ch: char) -> FileChangeStatus {
    match ch {
        'A' => FileChangeStatus::Added,
        'D' => FileChangeStatus::Deleted,
        'R' | 'C' => FileChangeStatus::Renamed,
        'U' => FileChangeStatus::Conflicted,
        '?' => FileChangeStatus::Untracked,
        _ => FileChangeStatus::Modified,
    }
}

pub async fn get_git_status(cwd: &Path) -> Result<GitStatusResponse> {
    let checked_at = now_millis();
    let Some(repo_root) = find_git_root(cwd).await else {
        return Ok(GitStatusResponse {
            is_git_repo: false,
            repo_root: None,
            branch: None,
            detached: false,
            head_oid: None,
            head_short_oid: None,
            head_subject: None,
            upstream: None,
            ahead: 0,
            behind: 0,
            staged: Vec::new(),
            unstaged: Vec::new(),
            untracked: Vec::new(),
            conflicted: Vec::new(),
            total_dirty: 0,
            checked_at,
        });
    };

    let out = run_git(
        &repo_root,
        &[
            "status",
            "--porcelain=v2",
            "--branch",
            "-z",
            "--untracked-files=all",
        ],
        &[],
    )
    .await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        bail!("git status failed: {}", stderr.trim());
    }

    let mut branch: Option<String> = None;
    let mut detached = false;
    let mut head_oid: Option<String> = None;
    let mut upstream: Option<String> = None;
    let mut ahead = 0u32;
    let mut behind = 0u32;
    let mut staged = Vec::new();
    let mut unstaged = Vec::new();
    let mut untracked = Vec::new();
    let mut conflicted = Vec::new();

    let parts: Vec<&[u8]> = out.stdout.split(|&b| b == 0).collect();
    let mut i = 0;
    while i < parts.len() {
        let rec = parts[i];
        if rec.is_empty() {
            i += 1;
            continue;
        }
        let s = String::from_utf8_lossy(rec);
        if let Some(rest) = s.strip_prefix("# branch.oid ") {
            let oid = rest.trim();
            if oid != "(initial)" && !oid.is_empty() {
                head_oid = Some(oid.to_string());
            }
        } else if let Some(rest) = s.strip_prefix("# branch.head ") {
            let head = rest.trim();
            if head == "(detached)" {
                detached = true;
                branch = Some("HEAD (detached)".to_string());
            } else if !head.is_empty() {
                branch = Some(head.to_string());
            }
        } else if let Some(rest) = s.strip_prefix("# branch.upstream ") {
            let up = rest.trim();
            if !up.is_empty() {
                upstream = Some(up.to_string());
            }
        } else if let Some(rest) = s.strip_prefix("# branch.ab ") {
            for tok in rest.split_whitespace() {
                if let Some(a) = tok.strip_prefix('+') {
                    ahead = a.parse::<u32>().unwrap_or(0);
                } else if let Some(b) = tok.strip_prefix('-') {
                    behind = b.parse::<u32>().unwrap_or(0);
                }
            }
        } else if let Some(rest) = s.strip_prefix("1 ") {
            // 1 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <path>
            let fields: Vec<&str> = rest.splitn(8, ' ').collect();
            if fields.len() == 8 {
                let xy: Vec<char> = fields[0].chars().collect();
                let x = xy.first().copied().unwrap_or('.');
                let y = xy.get(1).copied().unwrap_or('.');
                let path = fields[7].to_string();
                if x != '.' {
                    staged.push(GitStatusFile {
                        path: path.clone(),
                        old_path: None,
                        status: map_porcelain_char(x),
                        scope: GitDiffScope::Staged,
                        index_status: x.to_string(),
                        worktree_status: y.to_string(),
                    });
                }
                if y != '.' {
                    unstaged.push(GitStatusFile {
                        path,
                        old_path: None,
                        status: map_porcelain_char(y),
                        scope: GitDiffScope::Unstaged,
                        index_status: x.to_string(),
                        worktree_status: y.to_string(),
                    });
                }
            }
        } else if let Some(rest) = s.strip_prefix("2 ") {
            // 2 <XY> <sub> <mH> <mI> <mW> <hH> <hI> <X><score> <path>\0<origPath>
            let fields: Vec<&str> = rest.splitn(9, ' ').collect();
            let orig_path = parts
                .get(i + 1)
                .map(|b| String::from_utf8_lossy(b).into_owned());
            i += 1; // consume origPath entry
            if fields.len() == 9 {
                let xy: Vec<char> = fields[0].chars().collect();
                let x = xy.first().copied().unwrap_or('.');
                let y = xy.get(1).copied().unwrap_or('.');
                let path = fields[8].to_string();
                if x != '.' {
                    staged.push(GitStatusFile {
                        path: path.clone(),
                        old_path: orig_path.clone(),
                        status: map_porcelain_char(x),
                        scope: GitDiffScope::Staged,
                        index_status: x.to_string(),
                        worktree_status: y.to_string(),
                    });
                }
                if y != '.' {
                    unstaged.push(GitStatusFile {
                        path,
                        old_path: orig_path,
                        status: map_porcelain_char(y),
                        scope: GitDiffScope::Unstaged,
                        index_status: x.to_string(),
                        worktree_status: y.to_string(),
                    });
                }
            }
        } else if let Some(rest) = s.strip_prefix("u ") {
            // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
            let fields: Vec<&str> = rest.splitn(10, ' ').collect();
            if fields.len() == 10 {
                let xy: Vec<char> = fields[0].chars().collect();
                let x = xy.first().copied().unwrap_or('U');
                let y = xy.get(1).copied().unwrap_or('U');
                conflicted.push(GitStatusFile {
                    path: fields[9].to_string(),
                    old_path: None,
                    status: FileChangeStatus::Conflicted,
                    scope: GitDiffScope::Conflicted,
                    index_status: x.to_string(),
                    worktree_status: y.to_string(),
                });
            }
        } else if let Some(path) = s.strip_prefix("? ") {
            untracked.push(GitStatusFile {
                path: path.to_string(),
                old_path: None,
                status: FileChangeStatus::Untracked,
                scope: GitDiffScope::Untracked,
                index_status: "?".to_string(),
                worktree_status: "?".to_string(),
            });
        }
        i += 1;
    }

    let head_short_oid = head_oid
        .as_deref()
        .map(|o| o.chars().take(7).collect::<String>());
    let head_subject = if head_oid.is_some() {
        run_git(&repo_root, &["log", "-1", "--format=%s"], &[])
            .await
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
    } else {
        None
    };

    // Count distinct dirty paths across staged/unstaged/untracked/conflicted
    let mut unique_paths = std::collections::HashSet::new();
    for f in staged
        .iter()
        .chain(unstaged.iter())
        .chain(untracked.iter())
        .chain(conflicted.iter())
    {
        unique_paths.insert(f.path.as_str());
    }
    let total_dirty = unique_paths.len();

    Ok(GitStatusResponse {
        is_git_repo: true,
        repo_root: Some(repo_root),
        branch,
        detached,
        head_oid,
        head_short_oid,
        head_subject,
        upstream,
        ahead,
        behind,
        staged,
        unstaged,
        untracked,
        conflicted,
        total_dirty,
        checked_at,
    })
}

pub fn synthesize_added_file_diff(path: &str, text: &str) -> (String, usize) {
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = if normalized.is_empty() {
        Vec::new()
    } else {
        normalized.lines().collect()
    };
    let count = lines.len();
    let mut out = String::new();
    out.push_str(&format!("diff --git a/{path} b/{path}\n"));
    out.push_str("new file mode 100644\n");
    out.push_str("--- /dev/null\n");
    out.push_str(&format!("+++ b/{path}\n"));
    if count > 0 {
        out.push_str(&format!("@@ -0,0 +1,{count} @@\n"));
        for line in &lines {
            out.push('+');
            out.push_str(line);
            out.push('\n');
        }
    }
    (out, count)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextDiffLineKind {
    Hunk,
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDiffLine {
    pub kind: TextDiffLineKind,
    pub old_line: Option<usize>,
    pub new_line: Option<usize>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputedTextDiff {
    pub lines: Vec<TextDiffLine>,
    pub additions: usize,
    pub deletions: usize,
}

const MAX_MYERS_D: usize = 2000;

/// Compute a real line-level diff with unified hunk grouping between `old_text`
/// and `new_text` using common prefix/suffix trimming + Myers O(ND) diff.
pub fn compute_text_diff(
    old_text: Option<&str>,
    new_text: &str,
    context_lines: usize,
) -> ComputedTextDiff {
    let old_norm = old_text.map(|s| s.replace("\r\n", "\n"));
    let new_norm = new_text.replace("\r\n", "\n");
    let old_lines: Vec<&str> = match old_norm.as_deref() {
        Some(s) if !s.is_empty() => s.lines().collect(),
        _ => Vec::new(),
    };
    let new_lines: Vec<&str> = if new_norm.is_empty() {
        Vec::new()
    } else {
        new_norm.lines().collect()
    };

    if old_lines.is_empty() && new_lines.is_empty() {
        return ComputedTextDiff {
            lines: Vec::new(),
            additions: 0,
            deletions: 0,
        };
    }

    if old_lines.is_empty() {
        let mut lines = Vec::with_capacity(new_lines.len() + 1);
        lines.push(TextDiffLine {
            kind: TextDiffLineKind::Hunk,
            old_line: None,
            new_line: None,
            text: format!("@@ -0,0 +1,{} @@", new_lines.len()),
        });
        for (idx, line) in new_lines.iter().enumerate() {
            lines.push(TextDiffLine {
                kind: TextDiffLineKind::Add,
                old_line: None,
                new_line: Some(idx + 1),
                text: (*line).to_string(),
            });
        }
        return ComputedTextDiff {
            lines,
            additions: new_lines.len(),
            deletions: 0,
        };
    }

    if new_lines.is_empty() {
        let mut lines = Vec::with_capacity(old_lines.len() + 1);
        lines.push(TextDiffLine {
            kind: TextDiffLineKind::Hunk,
            old_line: None,
            new_line: None,
            text: format!("@@ -1,{} +0,0 @@", old_lines.len()),
        });
        for (idx, line) in old_lines.iter().enumerate() {
            lines.push(TextDiffLine {
                kind: TextDiffLineKind::Del,
                old_line: Some(idx + 1),
                new_line: None,
                text: (*line).to_string(),
            });
        }
        return ComputedTextDiff {
            lines,
            additions: 0,
            deletions: old_lines.len(),
        };
    }

    let min_len = old_lines.len().min(new_lines.len());
    let mut prefix = 0usize;
    while prefix < min_len && old_lines[prefix] == new_lines[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < old_lines.len() - prefix
        && suffix < new_lines.len() - prefix
        && old_lines[old_lines.len() - 1 - suffix] == new_lines[new_lines.len() - 1 - suffix]
    {
        suffix += 1;
    }

    if prefix + suffix == old_lines.len() && prefix + suffix == new_lines.len() {
        return ComputedTextDiff {
            lines: Vec::new(),
            additions: 0,
            deletions: 0,
        };
    }

    let mid_old = &old_lines[prefix..old_lines.len() - suffix];
    let mid_new = &new_lines[prefix..new_lines.len() - suffix];
    let mid_ops = myers_diff_lines(mid_old, mid_new);

    let pre_keep = prefix.min(context_lines);
    let suf_keep = suffix.min(context_lines);
    let mut ops: Vec<(char, &str)> = Vec::with_capacity(pre_keep + mid_ops.len() + suf_keep);
    for line in &old_lines[prefix - pre_keep..prefix] {
        ops.push((' ', *line));
    }
    ops.extend(mid_ops);
    let suf_start = old_lines.len() - suffix;
    for line in &old_lines[suf_start..suf_start + suf_keep] {
        ops.push((' ', *line));
    }

    let mut additions = 0usize;
    let mut deletions = 0usize;
    let mut changed_indices = Vec::new();
    for (idx, (tag, _)) in ops.iter().enumerate() {
        match *tag {
            '+' => {
                additions += 1;
                changed_indices.push(idx);
            }
            '-' => {
                deletions += 1;
                changed_indices.push(idx);
            }
            _ => {}
        }
    }

    if changed_indices.is_empty() {
        return ComputedTextDiff {
            lines: Vec::new(),
            additions: 0,
            deletions: 0,
        };
    }

    let mut hunks: Vec<(usize, usize)> = Vec::new();
    for idx in changed_indices {
        let start = idx.saturating_sub(context_lines);
        let end = (idx + context_lines + 1).min(ops.len());
        if let Some(last) = hunks.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
            continue;
        }
        hunks.push((start, end));
    }

    let base_line = prefix - pre_keep + 1;
    let mut old_pos = Vec::with_capacity(ops.len() + 1);
    let mut new_pos = Vec::with_capacity(ops.len() + 1);
    let mut o_line = base_line;
    let mut n_line = base_line;
    for (tag, _) in &ops {
        old_pos.push(o_line);
        new_pos.push(n_line);
        match *tag {
            ' ' => {
                o_line += 1;
                n_line += 1;
            }
            '-' => o_line += 1,
            '+' => n_line += 1,
            _ => {}
        }
    }
    old_pos.push(o_line);
    new_pos.push(n_line);

    let mut lines = Vec::new();
    for (start, end) in hunks {
        let o_start = old_pos[start];
        let n_start = new_pos[start];
        let o_count = old_pos[end].saturating_sub(o_start);
        let n_count = new_pos[end].saturating_sub(n_start);
        lines.push(TextDiffLine {
            kind: TextDiffLineKind::Hunk,
            old_line: None,
            new_line: None,
            text: format!("@@ -{o_start},{o_count} +{n_start},{n_count} @@"),
        });

        let mut cur_old = o_start;
        let mut cur_new = n_start;
        for (tag, line) in &ops[start..end] {
            match *tag {
                ' ' => {
                    lines.push(TextDiffLine {
                        kind: TextDiffLineKind::Context,
                        old_line: Some(cur_old),
                        new_line: Some(cur_new),
                        text: (*line).to_string(),
                    });
                    cur_old += 1;
                    cur_new += 1;
                }
                '-' => {
                    lines.push(TextDiffLine {
                        kind: TextDiffLineKind::Del,
                        old_line: Some(cur_old),
                        new_line: None,
                        text: (*line).to_string(),
                    });
                    cur_old += 1;
                }
                '+' => {
                    lines.push(TextDiffLine {
                        kind: TextDiffLineKind::Add,
                        old_line: None,
                        new_line: Some(cur_new),
                        text: (*line).to_string(),
                    });
                    cur_new += 1;
                }
                _ => {}
            }
        }
    }

    ComputedTextDiff {
        lines,
        additions,
        deletions,
    }
}

/// Compute a real line-level unified diff between `old_text` and `new_text` (used for ACP fallback diffs).
pub fn build_unified_diff_from_texts(
    path: &str,
    old_text: Option<&str>,
    new_text: &str,
) -> (String, usize, usize) {
    let Some(old) = old_text else {
        let (diff, adds) = synthesize_added_file_diff(path, new_text);
        return (diff, adds, 0);
    };

    let diff = compute_text_diff(Some(old), new_text, 3);
    if diff.additions == 0 && diff.deletions == 0 {
        return (String::new(), 0, 0);
    }

    let mut out = String::new();
    out.push_str(&format!("diff --git a/{path} b/{path}\n"));
    out.push_str(&format!("--- a/{path}\n"));
    out.push_str(&format!("+++ b/{path}\n"));

    for line in &diff.lines {
        match line.kind {
            TextDiffLineKind::Hunk => {
                out.push_str(&line.text);
                out.push('\n');
            }
            TextDiffLineKind::Context => {
                out.push(' ');
                out.push_str(&line.text);
                out.push('\n');
            }
            TextDiffLineKind::Del => {
                out.push('-');
                out.push_str(&line.text);
                out.push('\n');
            }
            TextDiffLineKind::Add => {
                out.push('+');
                out.push_str(&line.text);
                out.push('\n');
            }
        }
    }

    (out, diff.additions, diff.deletions)
}

fn myers_diff_lines<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(char, &'a str)> {
    let n = old.len();
    let m = new.len();
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 {
        return new.iter().map(|l| ('+', *l)).collect();
    }
    if m == 0 {
        return old.iter().map(|l| ('-', *l)).collect();
    }

    let max_d = (n + m).min(MAX_MYERS_D);
    let offset = max_d as isize;
    let mut v = vec![0usize; 2 * max_d + 1];
    let mut trace: Vec<Vec<usize>> = Vec::new();
    let mut found_d: Option<usize> = None;

    'outer: for d in 0..=max_d {
        let d_isize = d as isize;
        let mut k = -d_isize;
        while k <= d_isize {
            let idx = (offset + k) as usize;
            let mut x = if k == -d_isize
                || (k != d_isize && v[(offset + k - 1) as usize] < v[(offset + k + 1) as usize])
            {
                v[(offset + k + 1) as usize]
            } else {
                v[(offset + k - 1) as usize] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && old[x] == new[y] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x == n && y == m {
                found_d = Some(d);
                break 'outer;
            }
            k += 2;
        }
        let mut snap = vec![0usize; 2 * d + 1];
        let mut k = -d_isize;
        while k <= d_isize {
            snap[(k + d_isize) as usize] = v[(offset + k) as usize];
            k += 2;
        }
        trace.push(snap);
    }

    let Some(end_d) = found_d else {
        let mut fallback = Vec::with_capacity(n + m);
        for l in old {
            fallback.push(('-', *l));
        }
        for l in new {
            fallback.push(('+', *l));
        }
        return fallback;
    };

    let mut ops = Vec::with_capacity(n + m);
    let mut x = n;
    let mut y = m;

    for d in (1..=end_d).rev() {
        let prev = &trace[d - 1];
        let prev_offset = (d - 1) as isize;
        let d_isize = d as isize;
        let k = x as isize - y as isize;

        let prev_k = if k == -d_isize
            || (k != d_isize
                && prev[(k - 1 + prev_offset) as usize] < prev[(k + 1 + prev_offset) as usize])
        {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev[(prev_k + prev_offset) as usize];
        let prev_y = (prev_x as isize - prev_k) as usize;

        while x > prev_x && y > prev_y {
            ops.push((' ', old[x - 1]));
            x -= 1;
            y -= 1;
        }

        if x == prev_x {
            ops.push(('+', new[y - 1]));
            y -= 1;
        } else {
            ops.push(('-', old[x - 1]));
            x -= 1;
        }
    }

    while x > 0 && y > 0 {
        ops.push((' ', old[x - 1]));
        x -= 1;
        y -= 1;
    }

    ops.reverse();
    ops
}

pub async fn get_git_file_diff(
    cwd: &Path,
    path: &str,
    scope: GitDiffScope,
) -> Result<GitDiffDetailResponse> {
    let repo_root = find_git_root(cwd)
        .await
        .context("Current working directory is not a Git repository")?;
    let rel_path = validate_repo_relative_path(path)?;
    let language = detect_language_for_path(&rel_path);

    if scope == GitDiffScope::Untracked {
        let abs = repo_root.join(&rel_path);
        let bytes = tokio::fs::read(&abs)
            .await
            .with_context(|| format!("Failed to read untracked file '{}'", rel_path))?;
        if is_likely_binary(&bytes) {
            return Ok(GitDiffDetailResponse {
                path: rel_path,
                old_path: None,
                status: FileChangeStatus::Untracked,
                additions: 0,
                deletions: 0,
                is_binary: true,
                truncated: false,
                language,
                unified_diff: String::new(),
                full_text: None,
                full_text_truncated: false,
            });
        }
        let raw_text = String::from_utf8_lossy(&bytes);
        let (full_text, full_text_truncated) = truncate_utf8_bytes(&raw_text, MAX_SNAPSHOT_BYTES);
        let (synth_diff, additions) = synthesize_added_file_diff(&rel_path, &raw_text);
        let (unified_diff, truncated) = truncate_utf8_bytes(&synth_diff, MAX_DIFF_BYTES);
        return Ok(GitDiffDetailResponse {
            path: rel_path,
            old_path: None,
            status: FileChangeStatus::Untracked,
            additions,
            deletions: 0,
            is_binary: false,
            truncated,
            language,
            unified_diff,
            full_text: Some(full_text),
            full_text_truncated,
        });
    }

    let diff_args: Vec<&str> = match scope {
        GitDiffScope::Staged => vec![
            "diff",
            "--cached",
            "--no-ext-diff",
            "-M",
            "-U3",
            "--no-color",
            "--",
            &rel_path,
        ],
        GitDiffScope::Unstaged | GitDiffScope::Conflicted => vec![
            "diff",
            "--no-ext-diff",
            "-M",
            "-U3",
            "--no-color",
            "--",
            &rel_path,
        ],
        GitDiffScope::Untracked => unreachable!(),
    };

    let diff_out = run_git(&repo_root, &diff_args, &[]).await?;
    let raw_diff = String::from_utf8_lossy(&diff_out.stdout);
    let mut is_binary = raw_diff.contains("Binary files ") && raw_diff.contains(" differ");

    let status = if scope == GitDiffScope::Conflicted {
        FileChangeStatus::Conflicted
    } else if raw_diff.contains("new file mode ") {
        FileChangeStatus::Added
    } else if raw_diff.contains("deleted file mode ") {
        FileChangeStatus::Deleted
    } else if raw_diff.contains("rename from ") {
        FileChangeStatus::Renamed
    } else {
        FileChangeStatus::Modified
    };

    let (unified_diff, truncated) = if is_binary {
        (String::new(), false)
    } else {
        truncate_utf8_bytes(&raw_diff, MAX_DIFF_BYTES)
    };
    let (additions, deletions) = if is_binary {
        (0, 0)
    } else {
        count_diff_stats(&raw_diff)
    };

    let (full_text, full_text_truncated) = if is_binary || status == FileChangeStatus::Deleted {
        (None, false)
    } else if scope == GitDiffScope::Staged {
        let spec = format!(":{rel_path}");
        match run_git(&repo_root, &["show", &spec], &[]).await {
            Ok(o) if o.status.success() => {
                if is_likely_binary(&o.stdout) {
                    is_binary = true;
                    (None, false)
                } else {
                    let s = String::from_utf8_lossy(&o.stdout);
                    let (t, tr) = truncate_utf8_bytes(&s, MAX_SNAPSHOT_BYTES);
                    (Some(t), tr)
                }
            }
            _ => (None, false),
        }
    } else {
        let abs = repo_root.join(&rel_path);
        match tokio::fs::read(&abs).await {
            Ok(bytes) => {
                if is_likely_binary(&bytes) {
                    is_binary = true;
                    (None, false)
                } else {
                    let s = String::from_utf8_lossy(&bytes);
                    let (t, tr) = truncate_utf8_bytes(&s, MAX_SNAPSHOT_BYTES);
                    (Some(t), tr)
                }
            }
            Err(_) => (None, false),
        }
    };

    Ok(GitDiffDetailResponse {
        path: rel_path,
        old_path: None,
        status,
        additions,
        deletions,
        is_binary,
        truncated,
        language,
        unified_diff: if is_binary { String::new() } else { unified_diff },
        full_text: if is_binary { None } else { full_text },
        full_text_truncated,
    })
}

fn parse_shortstat(line: &str) -> (usize, usize, usize) {
    let mut files = 0usize;
    let mut insertions = 0usize;
    let mut deletions = 0usize;
    for part in line.split(',') {
        let trimmed = part.trim();
        let num = trimmed
            .split_whitespace()
            .next()
            .and_then(|n| n.parse::<usize>().ok())
            .unwrap_or(0);
        if trimmed.contains("file") {
            files = num;
        } else if trimmed.contains("insertion") {
            insertions = num;
        } else if trimmed.contains("deletion") {
            deletions = num;
        }
    }
    (files, insertions, deletions)
}

pub async fn get_git_log(cwd: &Path, limit: usize) -> Result<GitLogResponse> {
    let Some(repo_root) = find_git_root(cwd).await else {
        return Ok(GitLogResponse {
            is_git_repo: false,
            commits: Vec::new(),
        });
    };

    let clamped = limit.clamp(1, 100);
    let n_arg = clamped.to_string();
    // Record separator \x1e, field separator \x1f
    let fmt = "--format=%x1e%H%x1f%h%x1f%s%x1f%an%x1f%ae%x1f%ct%x1f%cr%x1f";
    let out = run_git(&repo_root, &["log", "-n", &n_arg, fmt, "--shortstat"], &[]).await?;
    if !out.status.success() {
        // Unborn branch (no commits yet) returns exit code 128 — return empty commits cleanly
        return Ok(GitLogResponse {
            is_git_repo: true,
            commits: Vec::new(),
        });
    }

    let text = String::from_utf8_lossy(&out.stdout);
    let mut commits = Vec::new();
    for chunk in text.split('\x1e') {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        let fields: Vec<&str> = trimmed.split('\x1f').collect();
        if fields.len() < 7 {
            continue;
        }
        let shortstat_raw = fields.get(7).copied().unwrap_or("").trim();
        let (files_changed, insertions, deletions) = if shortstat_raw.is_empty() {
            (0, 0, 0)
        } else {
            parse_shortstat(shortstat_raw)
        };
        commits.push(GitCommitSummary {
            oid: fields[0].trim().to_string(),
            short_oid: fields[1].trim().to_string(),
            subject: fields[2].trim().to_string(),
            author_name: fields[3].trim().to_string(),
            author_email: fields[4].trim().to_string(),
            timestamp: fields[5].trim().parse::<i64>().unwrap_or(0),
            relative_time: fields[6].trim().to_string(),
            files_changed,
            insertions,
            deletions,
        });
    }

    Ok(GitLogResponse {
        is_git_repo: true,
        commits,
    })
}

pub async fn get_git_commit_detail(cwd: &Path, oid: &str) -> Result<GitCommitDetailResponse> {
    let repo_root = find_git_root(cwd)
        .await
        .context("Current working directory is not a Git repository")?;
    let valid_oid = validate_git_oid(oid)?;

    let meta_out = run_git(
        &repo_root,
        &[
            "show",
            "--no-patch",
            "--format=%H%x1f%h%x1f%s%x1f%an%x1f%ae%x1f%ct%x1f%cr%x1f%b",
            valid_oid,
        ],
        &[],
    )
    .await?;
    if !meta_out.status.success() {
        let stderr = String::from_utf8_lossy(&meta_out.stderr);
        bail!("git show failed: {}", stderr.trim());
    }
    let meta_str = String::from_utf8_lossy(&meta_out.stdout);
    let fields: Vec<&str> = meta_str.split('\x1f').collect();
    if fields.len() < 7 {
        bail!("Failed to parse commit metadata for {valid_oid}");
    }

    let raw_out = run_git(
        &repo_root,
        &[
            "diff-tree",
            "--no-commit-id",
            "-r",
            "-M",
            "--root",
            "--raw",
            "-z",
            valid_oid,
        ],
        &[],
    )
    .await?;
    let numstat_out = run_git(
        &repo_root,
        &[
            "diff-tree",
            "--no-commit-id",
            "-r",
            "-M",
            "--root",
            "--numstat",
            "-z",
            valid_oid,
        ],
        &[],
    )
    .await?;

    let raw_entries = if raw_out.status.success() {
        parse_raw_diff_z(&raw_out.stdout)
    } else {
        Vec::new()
    };
    let numstats = if numstat_out.status.success() {
        parse_numstat_z(&numstat_out.stdout)
    } else {
        HashMap::new()
    };

    let mut files = Vec::new();
    let mut total_additions = 0usize;
    let mut total_deletions = 0usize;
    for entry in raw_entries.into_iter().take(MAX_FILES_PER_DIFF) {
        let stat = numstats.get(&entry.path).copied().unwrap_or_default();
        total_additions += stat.additions;
        total_deletions += stat.deletions;
        files.push(GitCommitFileSummary {
            path: entry.path,
            old_path: entry.old_path,
            status: entry.status,
            additions: stat.additions,
            deletions: stat.deletions,
            is_binary: stat.is_binary,
        });
    }

    let commit = GitCommitSummary {
        oid: fields[0].trim().to_string(),
        short_oid: fields[1].trim().to_string(),
        subject: fields[2].trim().to_string(),
        author_name: fields[3].trim().to_string(),
        author_email: fields[4].trim().to_string(),
        timestamp: fields[5].trim().parse::<i64>().unwrap_or(0),
        relative_time: fields[6].trim().to_string(),
        files_changed: files.len(),
        insertions: total_additions,
        deletions: total_deletions,
    };

    let body = fields.get(7).copied().unwrap_or("").trim().to_string();

    Ok(GitCommitDetailResponse {
        commit,
        body,
        files,
        total_additions,
        total_deletions,
    })
}

pub async fn get_git_commit_file_diff(
    cwd: &Path,
    oid: &str,
    path: &str,
) -> Result<GitDiffDetailResponse> {
    let repo_root = find_git_root(cwd)
        .await
        .context("Current working directory is not a Git repository")?;
    let valid_oid = validate_git_oid(oid)?;
    let rel_path = validate_repo_relative_path(path)?;
    let language = detect_language_for_path(&rel_path);

    let diff_out = run_git(
        &repo_root,
        &[
            "show",
            "--format=",
            "--no-ext-diff",
            "-M",
            "-U3",
            "--no-color",
            valid_oid,
            "--",
            &rel_path,
        ],
        &[],
    )
    .await?;
    if !diff_out.status.success() {
        let stderr = String::from_utf8_lossy(&diff_out.stderr);
        bail!("git show file diff failed: {}", stderr.trim());
    }

    let raw_diff = String::from_utf8_lossy(&diff_out.stdout);
    let mut is_binary = raw_diff.contains("Binary files ") && raw_diff.contains(" differ");
    let status = if raw_diff.contains("new file mode ") {
        FileChangeStatus::Added
    } else if raw_diff.contains("deleted file mode ") {
        FileChangeStatus::Deleted
    } else if raw_diff.contains("rename from ") {
        FileChangeStatus::Renamed
    } else {
        FileChangeStatus::Modified
    };

    let (unified_diff, truncated) = if is_binary {
        (String::new(), false)
    } else {
        truncate_utf8_bytes(&raw_diff, MAX_DIFF_BYTES)
    };
    let (additions, deletions) = if is_binary {
        (0, 0)
    } else {
        count_diff_stats(&raw_diff)
    };

    let (full_text, full_text_truncated) = if is_binary || status == FileChangeStatus::Deleted {
        (None, false)
    } else {
        let spec = format!("{valid_oid}:{rel_path}");
        match run_git(&repo_root, &["show", &spec], &[]).await {
            Ok(o) if o.status.success() => {
                if is_likely_binary(&o.stdout) {
                    is_binary = true;
                    (None, false)
                } else {
                    let s = String::from_utf8_lossy(&o.stdout);
                    let (t, tr) = truncate_utf8_bytes(&s, MAX_SNAPSHOT_BYTES);
                    (Some(t), tr)
                }
            }
            _ => (None, false),
        }
    };

    Ok(GitDiffDetailResponse {
        path: rel_path,
        old_path: None,
        status,
        additions,
        deletions,
        is_binary,
        truncated,
        language,
        unified_diff: if is_binary { String::new() } else { unified_diff },
        full_text: if is_binary { None } else { full_text },
        full_text_truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command as StdCommand;

    fn git_sync(dir: &Path, args: &[&str]) {
        let st = StdCommand::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_AUTHOR_NAME", "Hmux Test")
            .env("GIT_AUTHOR_EMAIL", "test@hmux.local")
            .env("GIT_COMMITTER_NAME", "Hmux Test")
            .env("GIT_COMMITTER_EMAIL", "test@hmux.local")
            .status()
            .expect("spawn git");
        assert!(st.success(), "git {:?} failed", args);
    }

    #[tokio::test]
    async fn capture_tree_and_diff_preserves_real_index() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        git_sync(dir, &["init", "-b", "main"]);
        std::fs::write(dir.join("hello.txt"), "line1\nline2\n").unwrap();
        git_sync(dir, &["add", "hello.txt"]);
        git_sync(dir, &["commit", "-m", "initial commit"]);

        // Stage one modification before turn
        std::fs::write(dir.join("hello.txt"), "line1\nline2-staged\n").unwrap();
        git_sync(dir, &["add", "hello.txt"]);

        let before = capture_workspace_tree(dir).await.unwrap();

        // Simulate agent turn: modify hello.txt + create untracked file
        std::fs::write(dir.join("hello.txt"), "line1\nline2-staged\nline3-agent\n").unwrap();
        std::fs::write(dir.join("new_file.rs"), "fn main() {}\n").unwrap();

        let after = capture_workspace_tree(dir).await.unwrap();
        assert_ne!(before, after);

        let changes = diff_trees(dir, &before, &after).await.unwrap();
        assert_eq!(changes.len(), 2);

        let hello = changes.iter().find(|c| c.path == "hello.txt").unwrap();
        assert_eq!(hello.status, FileChangeStatus::Modified);
        assert_eq!(hello.additions, 1);
        assert_eq!(hello.deletions, 0);
        assert!(hello.unified_diff.contains("+line3-agent"));
        assert_eq!(
            hello.snapshot_text.as_deref(),
            Some("line1\nline2-staged\nline3-agent\n")
        );

        let added = changes.iter().find(|c| c.path == "new_file.rs").unwrap();
        assert_eq!(added.status, FileChangeStatus::Added);
        assert_eq!(added.additions, 1);

        // Verify real git status still shows new_file.rs as UNTRACKED (real index untouched!)
        let status = get_git_status(dir).await.unwrap();
        assert!(status.is_git_repo);
        assert_eq!(status.branch.as_deref(), Some("main"));
        assert_eq!(status.staged.len(), 1);
        assert_eq!(status.unstaged.len(), 1);
        assert_eq!(status.untracked.len(), 1);
        assert_eq!(status.untracked[0].path, "new_file.rs");

        // Verify git file diff for untracked + staged + unstaged
        let untracked_diff = get_git_file_diff(dir, "new_file.rs", GitDiffScope::Untracked)
            .await
            .unwrap();
        assert_eq!(untracked_diff.additions, 1);
        assert!(untracked_diff.unified_diff.contains("+fn main() {}"));

        // Verify git log + commit detail + commit file diff
        let log = get_git_log(dir, 10).await.unwrap();
        assert_eq!(log.commits.len(), 1);
        assert_eq!(log.commits[0].subject, "initial commit");

        let detail = get_git_commit_detail(dir, &log.commits[0].oid)
            .await
            .unwrap();
        assert_eq!(detail.files.len(), 1);
        assert_eq!(detail.files[0].path, "hello.txt");

        let cdiff = get_git_commit_file_diff(dir, &log.commits[0].oid, "hello.txt")
            .await
            .unwrap();
        assert!(cdiff.unified_diff.contains("+line1"));
        assert_eq!(cdiff.full_text.as_deref(), Some("line1\nline2\n"));
    }

    #[test]
    fn unified_diff_from_texts_computes_hunks() {
        let (diff, adds, dels) =
            build_unified_diff_from_texts("src/lib.rs", Some("a\nb\nc\n"), "a\nB\nc\nd\n");
        assert_eq!(adds, 2);
        assert_eq!(dels, 1);
        assert!(diff.contains("-b\n"));
        assert!(diff.contains("+B\n"));
        assert!(diff.contains("+d\n"));
    }

    #[test]
    fn unified_diff_from_large_file_with_distant_edits_does_not_mark_whole_file() {
        let old_lines: Vec<String> = (1..=1500).map(|i| format!("line_{i}")).collect();
        let mut new_lines = old_lines.clone();
        new_lines[19] = "line_20_edited".to_string();
        new_lines[1449] = "line_1450_edited".to_string();

        let old_text = format!("{}\n", old_lines.join("\n"));
        let new_text = format!("{}\n", new_lines.join("\n"));
        let (diff, adds, dels) =
            build_unified_diff_from_texts("src/big.rs", Some(&old_text), &new_text);
        assert_eq!(adds, 2);
        assert_eq!(dels, 2);
        assert!(diff.contains("@@ -17,7 +17,7 @@"));
        assert!(diff.contains("@@ -1447,7 +1447,7 @@"));
        assert!(diff.contains("-line_20\n+line_20_edited\n"));
        assert!(diff.contains("-line_1450\n+line_1450_edited\n"));
    }
}
