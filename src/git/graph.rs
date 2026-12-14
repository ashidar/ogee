//! Commit graph and commit detail loading.

use anyhow::Result;

use super::Repo;

/// One rendered line of `git log --graph`. Lines without a commit are the
/// connectors that keep the lanes aligned.
#[derive(Debug, Clone, Default)]
pub struct GraphLine {
    pub graph: String,
    pub hash: Option<String>,
    pub author: String,
    pub age: String,
    pub refs: Option<String>,
    pub subject: String,
}

#[derive(Debug, Clone, Default)]
pub struct Graph {
    pub lines: Vec<GraphLine>,
}

impl Graph {
    pub fn load(repo: &Repo, limit: usize) -> Result<Self> {
        let limit = format!("-n{limit}");
        let raw = repo.read(&[
            "log",
            "--graph",
            "--date-order",
            "--all",
            "--decorate=short",
            "--pretty=format:%x01%h%x02%an%x02%ar%x02%D%x02%s",
            &limit,
        ])?;
        let text = String::from_utf8_lossy(&raw);

        let mut lines = Vec::new();
        for raw_line in text.lines() {
            if let Some((graph, info)) = raw_line.split_once('\u{1}') {
                let mut fields = info.split('\u{2}');
                let hash = fields.next().unwrap_or_default().to_string();
                let author = fields.next().unwrap_or_default().to_string();
                let age = fields.next().unwrap_or_default().to_string();
                let refs = fields.next().unwrap_or_default().trim().to_string();
                let subject = fields.next().unwrap_or_default().to_string();
                if hash.is_empty() {
                    continue;
                }
                lines.push(GraphLine {
                    graph: graph.to_string(),
                    hash: Some(hash),
                    author,
                    age,
                    refs: (!refs.is_empty()).then_some(refs),
                    subject,
                });
            } else if !raw_line.is_empty() {
                lines.push(GraphLine {
                    graph: raw_line.to_string(),
                    ..GraphLine::default()
                });
            }
        }
        Ok(Self { lines })
    }

    pub fn commit_count(&self) -> usize {
        self.lines.iter().filter(|line| line.hash.is_some()).count()
    }

    pub fn first_commit(&self) -> Option<usize> {
        self.lines.iter().position(|line| line.hash.is_some())
    }

    pub fn last_commit(&self) -> Option<usize> {
        self.lines.iter().rposition(|line| line.hash.is_some())
    }

    /// Next commit line in the given direction, skipping connectors.
    pub fn step(&self, from: usize, delta: isize) -> Option<usize> {
        if delta == 0 {
            return None;
        }
        let mut index = from as isize;
        loop {
            index += delta.signum();
            if index < 0 || index as usize >= self.lines.len() {
                return None;
            }
            if self.lines[index as usize].hash.is_some() {
                return Some(index as usize);
            }
        }
    }

    pub fn line(&self, index: usize) -> Option<&GraphLine> {
        self.lines.get(index)
    }
}

#[derive(Debug, Clone, Default)]
pub struct CommitDetail {
    pub hash: String,
    pub author: String,
    pub age: String,
    pub subject: String,
    pub message: String,
    pub diff: Vec<String>,
}

impl CommitDetail {
    pub fn load(repo: &Repo, hash: &str) -> Result<Self> {
        let raw = repo.read(&["show", "-s", "--format=%H%x00%an%x00%ar%x00%s%x00%B", hash])?;
        let text = String::from_utf8_lossy(&raw);
        let mut fields = text.splitn(5, '\u{0}');
        let full_hash = fields.next().unwrap_or_default().to_string();
        let author = fields.next().unwrap_or_default().to_string();
        let age = fields.next().unwrap_or_default().to_string();
        let subject = fields.next().unwrap_or_default().to_string();
        let message = fields.next().unwrap_or_default().trim_end().to_string();

        let raw = repo.read(&[
            "show",
            "--no-color",
            "--no-ext-diff",
            "--format=",
            "--stat",
            "--patch",
            // A merge has no diff of its own; show the change against its
            // first parent instead of an empty panel.
            "-m",
            "--first-parent",
            hash,
        ])?;
        let text = String::from_utf8_lossy(&raw);
        let mut diff: Vec<String> = text
            .lines()
            .skip_while(|line| line.trim().is_empty())
            .map(str::to_string)
            .collect();
        const MAX_LINES: usize = 4_000;
        if diff.len() > MAX_LINES {
            diff.truncate(MAX_LINES);
            diff.push("… (diff truncated)".to_string());
        }

        Ok(Self {
            hash: full_hash,
            author,
            age,
            subject,
            message,
            diff,
        })
    }

    pub fn short_hash(&self) -> &str {
        self.hash.get(..7).unwrap_or(&self.hash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(lines: Vec<GraphLine>) -> Graph {
        Graph { lines }
    }

    fn commit(hash: &str) -> GraphLine {
        GraphLine {
            hash: Some(hash.to_string()),
            ..GraphLine::default()
        }
    }

    #[test]
    fn steps_over_connector_lines() {
        let graph = graph(vec![
            commit("a"),
            GraphLine::default(),
            GraphLine::default(),
            commit("b"),
            commit("c"),
        ]);
        assert_eq!(graph.first_commit(), Some(0));
        assert_eq!(graph.last_commit(), Some(4));
        assert_eq!(graph.step(0, 1), Some(3));
        assert_eq!(graph.step(3, 1), Some(4));
        assert_eq!(graph.step(4, 1), None);
        assert_eq!(graph.step(4, -1), Some(3));
        assert_eq!(graph.step(0, -1), None);
    }

    #[test]
    fn counts_only_commits() {
        let graph = graph(vec![commit("a"), GraphLine::default(), commit("b")]);
        assert_eq!(graph.commit_count(), 2);
    }
}
