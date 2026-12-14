//! Thin, single-entry-point wrapper around the `git` CLI.
//!
//! Everything ongit does to a repository goes through [`Repo`]. That keeps
//! command logging, environment handling and error messages consistent, and
//! makes it trivial to test the UI against a real repository.

pub mod diff;
pub mod graph;
pub mod ops;
pub mod patch;
pub mod status;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, bail};

/// A discovered git repository.
///
/// Cloning a `Repo` is cheap and shares the command log, so background jobs
/// can use their own handle while the UI keeps recording to the same history.
#[derive(Debug, Clone)]
pub struct Repo {
    root: PathBuf,
    git_dir: PathBuf,
    managed: bool,
    log: Arc<Mutex<VecDeque<String>>>,
}

impl Repo {
    /// Discover the repository containing `path`.
    pub fn discover(path: &Path) -> Result<Self> {
        let root_output = Command::new("git")
            .arg("-C")
            .arg(path)
            .args(["rev-parse", "--show-toplevel"])
            .output()
            .context("failed to run `git`; is git installed?")?;
        if !root_output.status.success() {
            let stderr = String::from_utf8_lossy(&root_output.stderr);
            let stderr = stderr.trim();
            let detail = if stderr.is_empty() {
                "not a git repository".to_string()
            } else {
                stderr.to_string()
            };
            bail!("{detail}");
        }
        let root = PathBuf::from(trim_end(&root_output.stdout));

        let git_dir_output = Command::new("git")
            .arg("-C")
            .arg(&root)
            .args(["rev-parse", "--absolute-git-dir"])
            .output()
            .context("failed to run `git rev-parse`")?;
        if !git_dir_output.status.success() {
            bail!(
                "failed to locate .git directory: {}",
                String::from_utf8_lossy(&git_dir_output.stderr).trim()
            );
        }
        let git_dir = PathBuf::from(trim_end(&git_dir_output.stdout));

        Ok(Self {
            root,
            git_dir,
            managed: true,
            log: Arc::new(Mutex::new(VecDeque::new())),
        })
    }

    /// Wrap a plain directory that is not (inside) a git repository. Git
    /// commands still run and fail with git's message, but the Explorer, file
    /// tabs and editor keep working.
    pub fn plain(path: &Path) -> Result<Self> {
        let root = std::fs::canonicalize(path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let root = if root.is_file() {
            root.parent().map(Path::to_path_buf).unwrap_or(root)
        } else {
            root
        };
        Ok(Self {
            git_dir: root.join(".git"),
            root,
            managed: false,
            log: Arc::new(Mutex::new(VecDeque::new())),
        })
    }

    /// Whether this handle points at a real git repository.
    pub fn is_repository(&self) -> bool {
        self.managed
    }

    /// Working tree root (the directory containing `.git`).
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Absolute path of the git directory.
    pub fn git_dir(&self) -> &Path {
        &self.git_dir
    }

    /// Run git without a terminal attached, returning the raw output.
    ///
    /// `GIT_OPTIONAL_LOCKS=0` prevents read-only commands such as `status`
    /// from rewriting the index, which would otherwise feed our own file
    /// watcher and cause refresh loops. `GIT_LITERAL_PATHSPECS=1` keeps the
    /// paths we pass on the command line literal: without it `git add` and
    /// `git restore` expand wildcards such as `[` or `?` in a file name and
    /// touch unrelated files.
    pub fn run(&self, args: &[&str]) -> Result<Output> {
        self.run_with_env(args, &[])
    }

    /// Like [`Repo::run`], with extra environment variables. Used by network
    /// commands, which must never wait for terminal input or an editor.
    pub fn run_with_env(&self, args: &[&str], env: &[(&str, &str)]) -> Result<Output> {
        let output = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .env("GIT_OPTIONAL_LOCKS", "0")
            .env("GIT_LITERAL_PATHSPECS", "1")
            .envs(env.iter().copied())
            .stdin(Stdio::null())
            .output()
            .with_context(|| format!("failed to run `git {}`", args.join(" ")))?;
        self.record(args, &output);
        Ok(output)
    }

    /// Run git and return stdout, turning a non-zero exit into an error that
    /// includes git's stderr (which is usually the useful part).
    pub fn read(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = self.run(args)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stderr = stderr.trim();
            if stderr.is_empty() {
                bail!("`git {}` failed ({})", args.join(" "), output.status);
            }
            bail!("{stderr}");
        }
        Ok(output.stdout)
    }

    /// Run git with data on stdin. Used for `commit -F -` and `git apply`.
    /// Optional locks stay enabled here because these commands mutate state.
    pub fn run_with_stdin(&self, args: &[&str], stdin: &[u8]) -> Result<Output> {
        use std::io::Write;

        let mut child = Command::new("git")
            .arg("-C")
            .arg(&self.root)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("failed to run `git {}`", args.join(" ")))?;
        if let Some(mut pipe) = child.stdin.take() {
            if let Err(err) = pipe.write_all(stdin)
                && err.kind() != std::io::ErrorKind::BrokenPipe
            {
                return Err(err)
                    .with_context(|| format!("failed to write to `git {}`", args.join(" ")));
            }
        }
        let output = child
            .wait_with_output()
            .with_context(|| format!("failed to wait for `git {}`", args.join(" ")))?;
        self.record(args, &output);
        Ok(output)
    }

    /// Most recent git invocations, newest first.
    pub fn log_snapshot(&self) -> Vec<String> {
        match self.log.lock() {
            Ok(log) => log.iter().cloned().collect(),
            Err(_) => Vec::new(),
        }
    }

    fn record(&self, args: &[&str], output: &Output) {
        let code = output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "signal".to_string());
        let mut entry = format!("$ git {}\n  -> exit {code}", args.join(" "));
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            let text = if stderr.trim().is_empty() {
                stdout.trim()
            } else {
                stderr.trim()
            };
            if !text.is_empty() {
                entry.push('\n');
                entry.push_str(&indent(text, "  "));
            }
        }
        if let Ok(mut log) = self.log.lock() {
            log.push_front(entry);
            log.truncate(200);
        }
    }
}

fn trim_end(bytes: &[u8]) -> String {
    // Trim the line ending git appends, not whitespace: a repository directory
    // may legitimately end in a space.
    String::from_utf8_lossy(bytes)
        .trim_end_matches(['\n', '\r'])
        .to_string()
}

fn indent(text: &str, prefix: &str) -> String {
    text.lines()
        .map(|line| format!("{prefix}{line}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_dirs_are_not_repositories_but_still_have_a_root() {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = Repo::plain(dir.path()).expect("plain repo");
        assert!(!repo.is_repository());
        assert_eq!(repo.root(), dir.path().canonicalize().expect("canonical"));
        assert!(Repo::discover(dir.path()).is_err());
    }

    #[test]
    fn trims_only_the_line_ending_from_rev_parse_output() {
        assert_eq!(trim_end(b"/tmp/repo\n"), "/tmp/repo");
        assert_eq!(trim_end(b"/tmp/repo\r\n"), "/tmp/repo");
        assert_eq!(trim_end(b"/tmp/repo \n"), "/tmp/repo ");
    }
}
