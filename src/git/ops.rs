//! Repository mutations: staging, unstaging, discarding and committing.
//!
//! All commands run through the `git` CLI so hooks, filters and the user's
//! configuration behave exactly as they would in a terminal.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};

use super::Repo;
use super::status::{Change, Kind};

/// Whether the repository has at least one commit.
pub fn has_head(repo: &Repo) -> bool {
    repo.run(&["rev-parse", "--verify", "--quiet", "HEAD"])
        .map(|output| output.status.success())
        .unwrap_or(false)
}

pub fn stage(repo: &Repo, path: &str) -> Result<()> {
    run(repo, &["add", "--", path])
}

pub fn stage_all(repo: &Repo) -> Result<()> {
    run(repo, &["add", "-A"])
}

pub fn unstage(repo: &Repo, change: &Change) -> Result<()> {
    let mut args: Vec<&str> = Vec::with_capacity(6);
    if has_head(repo) {
        args.extend(["restore", "--staged", "--"]);
    } else {
        // Before the first commit there is no HEAD to restore from.
        args.extend(["rm", "--cached", "--quiet", "--"]);
    }
    args.push(&change.path);
    // A staged rename also carries the deletion of the old path; leaving it
    // out would commit a removal without its replacement. A copy has no such
    // deletion, and unstaging its source could drop unrelated staged changes.
    if change.kind == Kind::Rename
        && let Some(orig_path) = change.orig_path.as_deref()
    {
        args.push(orig_path);
    }
    run(repo, &args)
}

pub fn unstage_all(repo: &Repo) -> Result<()> {
    if has_head(repo) {
        run(repo, &["restore", "--staged", "--", "."])
    } else {
        run(repo, &["rm", "--cached", "-r", "--quiet", "--", "."])
    }
}

/// Discard the working tree changes of a tracked file. Untracked files are
/// moved to the macOS trash instead of being deleted outright.
pub fn discard(repo: &Repo, change: &Change) -> Result<()> {
    if change.kind == Kind::Unmerged {
        bail!("resolve the conflict before discarding it");
    }
    if change.kind == Kind::Untracked {
        return move_to_trash(&repo.root().join(&change.path));
    }
    run(repo, &["restore", "--", &change.path])
}

/// Move a file or folder from the working tree to the trash. Used by the
/// Explorer's delete action, so removal can still be undone outside ongit.
pub fn delete_path(repo: &Repo, path: &str) -> Result<()> {
    move_to_trash(&repo.root().join(path))
}

/// Apply a patch produced by [`super::patch::build`]. `cached` targets the
/// index (staging/unstaging) and otherwise the working tree (discarding).
pub fn apply_patch(repo: &Repo, patch: &str, cached: bool) -> Result<()> {
    let mut args = vec!["apply", "--recount", "--whitespace=nowarn"];
    if cached {
        args.push("--cached");
    }
    args.push("-");
    let output = repo.run_with_stdin(&args, patch.as_bytes())?;
    if !output.status.success() {
        bail!("{}", failure_text(&output));
    }
    Ok(())
}

/// Create a commit and return the short hash.
pub fn commit(repo: &Repo, message: &str, amend: bool) -> Result<String> {
    let mut args = vec!["commit"];
    if amend {
        args.push("--amend");
    }
    args.extend_from_slice(&["-F", "-"]);
    let output = repo.run_with_stdin(&args, message.as_bytes())?;
    if !output.status.success() {
        bail!("{}", failure_text(&output));
    }
    let head = repo.read(&["rev-parse", "--short", "HEAD"])?;
    Ok(String::from_utf8_lossy(&head).trim().to_string())
}

/// The full message of HEAD, used to prefill amend.
pub fn last_commit_message(repo: &Repo) -> Result<String> {
    let raw = repo.read(&["log", "-1", "--format=%B"])?;
    Ok(String::from_utf8_lossy(&raw).trim_end().to_string())
}

/// Environment shared by commands that talk to a remote. A TUI has no
/// terminal to prompt on and no editor to open, so git should fail cleanly
/// instead of waiting forever.
const NETWORK_ENV: &[(&str, &str)] = &[
    ("GIT_TERMINAL_PROMPT", "0"),
    ("GIT_EDITOR", "true"),
    ("GIT_MERGE_AUTOEDIT", "no"),
];

/// Fetch from the default remote and return a short, human-readable summary.
pub fn fetch(repo: &Repo) -> Result<String> {
    let output = network(repo, &["fetch"])?;
    Ok(summarize(&output, "Already up to date"))
}

/// Pull the current branch from its upstream. `--no-edit` keeps a merge
/// commit from opening an editor.
pub fn pull(repo: &Repo) -> Result<String> {
    let output = network(repo, &["pull", "--no-edit"])?;
    Ok(summarize(&output, "Already up to date"))
}

/// Push the current branch to its upstream.
pub fn push(repo: &Repo) -> Result<String> {
    let output = network(repo, &["push"])?;
    Ok(summarize(&output, "Everything up-to-date"))
}

fn network(repo: &Repo, args: &[&str]) -> Result<std::process::Output> {
    let output = repo.run_with_env(args, NETWORK_ENV)?;
    if !output.status.success() {
        bail!("{}", failure_text(&output));
    }
    Ok(output)
}

fn summarize(output: &std::process::Output, fallback: &str) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let text = if stdout.trim().is_empty() {
        stderr.as_ref()
    } else {
        stdout.as_ref()
    };
    text.lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn run(repo: &Repo, args: &[&str]) -> Result<()> {
    let output = repo.run(args)?;
    if !output.status.success() {
        bail!("{}", failure_text(&output));
    }
    Ok(())
}

fn failure_text(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let text = if stderr.trim().is_empty() {
        stdout.trim()
    } else {
        stderr.trim()
    };
    if text.is_empty() {
        format!("git exited with {}", output.status)
    } else {
        text.to_string()
    }
}

fn move_to_trash(path: &Path) -> Result<()> {
    let trash = trash_dir()?;
    fs::create_dir_all(&trash).with_context(|| format!("failed to create {}", trash.display()))?;

    #[cfg(target_os = "linux")]
    let original = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .context("could not determine the working directory")?
            .join(path)
    };
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "untitled".to_string());
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis())
        .unwrap_or(0);
    let mut destination = trash.join(format!("{name}.{stamp}"));
    let mut suffix = 1u32;
    while destination.exists() {
        destination = trash.join(format!("{name}.{stamp}.{suffix}"));
        suffix += 1;
    }

    #[cfg(target_os = "linux")]
    let info = write_trash_info(&original, &destination)?;

    match fs::rename(path, &destination) {
        Ok(()) => Ok(()),
        Err(rename_error) => {
            // A rename fails across file systems, for example when the
            // repository is on an external volume and the Trash is on the home
            // volume. Deleting outright would lose a file the UI promised to
            // move to the Trash, so copy it and remove the source afterwards.
            match copy_to_trash(path, &destination) {
                Ok(()) => remove_source(path)
                    .with_context(|| format!("failed to remove {}", path.display())),
                Err(copy_error) => {
                    #[cfg(target_os = "linux")]
                    let _ = fs::remove_file(&info);
                    // Remove whatever part of the copy exists.
                    let _ = match fs::symlink_metadata(&destination) {
                        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(&destination),
                        _ => fs::remove_file(&destination),
                    };
                    Err(rename_error).with_context(|| {
                        format!(
                            "could not move {} to the Trash (copying it failed too: {copy_error})",
                            path.display()
                        )
                    })
                }
            }
        }
    }
}

/// Copy a file or directory so [`move_to_trash`] can fall back to a real
/// removal when the Trash lives on another file system.
fn copy_to_trash(from: &Path, to: &Path) -> std::io::Result<()> {
    let metadata = fs::symlink_metadata(from)?;
    #[cfg(unix)]
    if metadata.file_type().is_symlink() {
        return std::os::unix::fs::symlink(fs::read_link(from)?, to);
    }
    if metadata.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy_to_trash(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    fs::copy(from, to).map(|_| ())
}

fn remove_source(path: &Path) -> std::io::Result<()> {
    if fs::symlink_metadata(path)?.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    }
}

#[cfg(target_os = "macos")]
fn trash_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("ONGIT_TRASH_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".Trash"))
}

/// Linux follows the freedesktop.org trash specification: files live in
/// `$XDG_DATA_HOME/Trash/files` with metadata next to them.
#[cfg(not(target_os = "macos"))]
fn trash_dir() -> Result<PathBuf> {
    if let Some(dir) = std::env::var_os("ONGIT_TRASH_DIR") {
        return Ok(PathBuf::from(dir));
    }
    let data = match std::env::var_os("XDG_DATA_HOME") {
        Some(dir) => PathBuf::from(dir),
        None => {
            let home = std::env::var_os("HOME").context("HOME is not set")?;
            PathBuf::from(home).join(".local").join("share")
        }
    };
    Ok(data.join("Trash").join("files"))
}

#[cfg(target_os = "linux")]
fn write_trash_info(original: &Path, destination: &Path) -> Result<PathBuf> {
    let info_dir = destination
        .parent()
        .and_then(Path::parent)
        .map(|trash| trash.join("info"))
        .context("trash directory has no parent")?;
    fs::create_dir_all(&info_dir)
        .with_context(|| format!("failed to create {}", info_dir.display()))?;

    let name = destination
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "untitled".to_string());
    let info = info_dir.join(format!("{name}.trashinfo"));
    let path = percent_encode(&original.to_string_lossy());
    let body = format!(
        "[Trash Info]\nPath={path}\nDeletionDate={}\n",
        timestamp_now()
    );
    fs::write(&info, body).with_context(|| format!("failed to write {}", info.display()))?;
    Ok(info)
}

#[cfg(target_os = "linux")]
fn percent_encode(path: &str) -> String {
    let mut encoded = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `YYYY-MM-DDTHH:MM:SS` in UTC, as required by the trash specification.
#[cfg(target_os = "linux")]
fn timestamp_now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs() as i64)
        .unwrap_or(0);
    let days = seconds.div_euclid(86_400);
    let remaining = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}",
        remaining / 3_600,
        (remaining % 3_600) / 60,
        remaining % 60
    )
}

#[cfg(target_os = "linux")]
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    (year, month as u32, day as u32)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_paths_for_trash_info() {
        assert_eq!(
            percent_encode("/tmp/a file #1.txt"),
            "/tmp/a%20file%20%231.txt"
        );
        assert_eq!(
            percent_encode("/tmp/日本語"),
            "/tmp/%E6%97%A5%E6%9C%AC%E8%AA%9E"
        );
    }

    #[test]
    fn converts_unix_days_to_a_date() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_723), (2024, 1, 1));
    }
}
