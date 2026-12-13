//! File tree used by the Explorer activity.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;

use crate::git::Repo;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub name: String,
    pub depth: usize,
    pub is_dir: bool,
}

#[derive(Debug, Default)]
struct Node {
    name: String,
    path: String,
    is_dir: bool,
    children: BTreeMap<String, Node>,
}

impl Node {
    fn insert(&mut self, path: &str) {
        let mut node = self;
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        for (index, part) in parts.iter().enumerate() {
            let is_file = index + 1 == parts.len();
            let prefix = {
                let mut prefix = String::new();
                for part in &parts[..=index] {
                    if !prefix.is_empty() {
                        prefix.push('/');
                    }
                    prefix.push_str(part);
                }
                prefix
            };
            node = node
                .children
                .entry((*part).to_string())
                .or_insert_with(|| Node {
                    name: (*part).to_string(),
                    path: prefix.clone(),
                    is_dir: !is_file,
                    children: BTreeMap::new(),
                });
            node.is_dir = !is_file;
        }
    }
}

impl Node {
    fn collect_dirs(&self, expanded: &mut BTreeSet<String>) {
        for child in self.children.values() {
            if child.is_dir {
                expanded.insert(child.path.clone());
                child.collect_dirs(expanded);
            }
        }
    }

    fn find(&self, path: &str) -> Option<&Node> {
        let mut node = self;
        for part in path.split('/').filter(|part| !part.is_empty()) {
            node = node.children.get(part)?;
        }
        Some(node)
    }
}

#[derive(Debug, Default)]
pub struct Explorer {
    root: Node,
    expanded: BTreeSet<String>,
    pub visible: Vec<Entry>,
    pub selected: usize,
    pub offset: usize,
    pub view_height: usize,
}

impl Explorer {
    pub fn load(repo: &Repo) -> Result<Self> {
        let mut explorer = Self::default();
        explorer.reload(repo)?;
        Ok(explorer)
    }

    fn reload(&mut self, repo: &Repo) -> Result<()> {
        if !repo.is_repository() {
            let mut files = Vec::new();
            walk_files(repo.root(), repo.root(), &mut files);
            let mut root = Node::default();
            for path in &files {
                root.insert(path);
            }
            self.apply(root);
            return Ok(());
        }

        let output = repo.read(&["ls-files", "-co", "--exclude-standard", "-z"])?;
        let mut root = Node::default();
        for raw in output.split(|byte| *byte == 0) {
            if raw.is_empty() {
                continue;
            }
            let path = String::from_utf8_lossy(raw);
            if repo.root().join(path.as_ref()).is_file() {
                root.insert(path.as_ref());
            }
        }
        self.apply(root);
        Ok(())
    }

    fn apply(&mut self, root: Node) {
        self.root = root;

        // Folders start collapsed so the tree opens at the top level; the user
        // expands the folders they need with `enter`, `space` or a click.
        let selected = self
            .visible
            .get(self.selected)
            .map(|entry| entry.path.clone());
        self.rebuild_visible(selected.as_deref());
    }

    pub fn refresh(&mut self, repo: &Repo) -> Result<()> {
        self.reload(repo)
    }

    fn rebuild_visible(&mut self, selected: Option<&str>) {
        self.visible.clear();
        flatten(&self.root, 0, &self.expanded, &mut self.visible);
        if self.visible.is_empty() {
            self.selected = 0;
            self.offset = 0;
            return;
        }
        self.selected = selected
            .and_then(|path| self.visible.iter().position(|entry| entry.path == path))
            .unwrap_or_else(|| self.selected.min(self.visible.len() - 1));
        self.ensure_visible();
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        self.visible.get(self.selected)
    }

    pub fn set_view_height(&mut self, height: usize) {
        self.view_height = height;
        self.ensure_visible();
    }

    pub fn is_expanded(&self, path: &str) -> bool {
        self.expanded.contains(path)
    }

    pub fn move_selection(&mut self, delta: isize) {
        if self.visible.is_empty() {
            return;
        }
        let max = self.visible.len() - 1;
        self.selected = (self.selected as isize + delta).clamp(0, max as isize) as usize;
        self.ensure_visible();
    }

    pub fn select_first(&mut self) {
        self.selected = 0;
        self.ensure_visible();
    }

    pub fn select_last(&mut self) {
        self.selected = self.visible.len().saturating_sub(1);
        self.ensure_visible();
    }

    pub fn toggle_selected(&mut self) {
        let Some(entry) = self.visible.get(self.selected).cloned() else {
            return;
        };
        if !entry.is_dir {
            return;
        }
        if !self.expanded.remove(&entry.path) {
            self.expanded.insert(entry.path.clone());
        }
        self.rebuild_visible(Some(&entry.path));
    }

    /// Open one level of the selected folder. An already-open folder moves the
    /// selection to its first child, like a file manager's right arrow.
    pub fn expand_selected(&mut self) {
        let Some(entry) = self.visible.get(self.selected).cloned() else {
            return;
        };
        if !entry.is_dir {
            return;
        }
        if self.expanded.contains(&entry.path) {
            let first_child = self.visible.get(self.selected + 1);
            if first_child.is_some_and(|child| child.depth > entry.depth) {
                self.selected += 1;
                self.ensure_visible();
            }
            return;
        }
        self.expanded.insert(entry.path.clone());
        self.rebuild_visible(Some(&entry.path));
    }

    /// Close the selected folder, or move to the folder that contains a file
    /// or an already closed folder.
    pub fn collapse_selected(&mut self) {
        let Some(entry) = self.visible.get(self.selected).cloned() else {
            return;
        };
        if entry.is_dir && self.expanded.remove(&entry.path) {
            self.rebuild_visible(Some(&entry.path));
            return;
        }
        if entry.depth == 0 {
            return;
        }
        let parent_depth = entry.depth - 1;
        if let Some(index) = self.visible[..self.selected]
            .iter()
            .rposition(|candidate| candidate.depth == parent_depth)
        {
            self.selected = index;
            self.ensure_visible();
        }
    }

    /// Expand a folder and every folder below it.
    pub fn expand_all(&mut self, path: &str) {
        let mut dirs = BTreeSet::new();
        if let Some(node) = self.root.find(path) {
            node.collect_dirs(&mut dirs);
        }
        self.expanded.insert(path.to_string());
        self.expanded.extend(dirs);
        self.rebuild_visible(Some(path));
    }

    /// Collapse a folder and every folder below it.
    pub fn collapse_all(&mut self, path: &str) {
        let prefix = format!("{path}/");
        self.expanded
            .retain(|expanded| expanded != path && !expanded.starts_with(&prefix));
        self.rebuild_visible(Some(path));
    }

    /// Expand the folders above `path` and select it.
    pub fn reveal(&mut self, path: &str) {
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        let mut prefix = String::new();
        for part in parts.iter().take(parts.len().saturating_sub(1)) {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            self.expanded.insert(prefix.clone());
        }
        self.rebuild_visible(None);
        if let Some(index) = self.visible.iter().position(|entry| entry.path == path) {
            self.selected = index;
            self.ensure_visible();
        }
    }

    /// Rewrite the expanded set after `from` has been renamed to `to`, so the
    /// subtree that was open stays open under the new name.
    pub fn rebase(&mut self, from: &str, to: &str) {
        let prefix = format!("{from}/");
        let next = std::mem::take(&mut self.expanded)
            .into_iter()
            .map(|path| {
                if path == from {
                    to.to_string()
                } else if let Some(rest) = path.strip_prefix(&prefix) {
                    format!("{to}/{rest}")
                } else {
                    path
                }
            })
            .collect();
        self.expanded = next;
    }

    fn ensure_visible(&mut self) {
        if self.view_height == 0 {
            return;
        }
        if self.selected < self.offset {
            self.offset = self.selected;
        } else if self.selected >= self.offset + self.view_height {
            self.offset = self.selected + 1 - self.view_height;
        }
        let max = self.visible.len().saturating_sub(self.view_height);
        self.offset = self.offset.min(max);
    }
}

/// Recursively list files below `root` when there is no git index to consult.
/// `.git` is skipped and the walk is capped so a huge tree cannot stall the UI.
pub(crate) fn walk_files(root: &Path, dir: &Path, files: &mut Vec<String>) {
    const LIMIT: usize = 20_000;
    if files.len() >= LIMIT {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if files.len() >= LIMIT {
            return;
        }
        if entry.file_name().to_string_lossy() == ".git" {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            walk_files(root, &path, files);
        } else if kind.is_file()
            && let Ok(relative) = path.strip_prefix(root)
        {
            files.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

fn flatten(node: &Node, depth: usize, expanded: &BTreeSet<String>, out: &mut Vec<Entry>) {
    let mut children: Vec<&Node> = node.children.values().collect();
    children.sort_by(|left, right| {
        right
            .is_dir
            .cmp(&left.is_dir)
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
            .then_with(|| left.name.cmp(&right.name))
    });
    for child in children {
        out.push(Entry {
            path: child.path.clone(),
            name: child.name.clone(),
            depth,
            is_dir: child.is_dir,
        });
        if child.is_dir && expanded.contains(&child.path) {
            flatten(child, depth + 1, expanded, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn explorer(paths: &[&str]) -> Explorer {
        let mut root = Node::default();
        for path in paths {
            root.insert(path);
        }
        let mut explorer = Explorer {
            root,
            ..Explorer::default()
        };
        explorer.root.collect_dirs(&mut explorer.expanded);
        explorer.rebuild_visible(None);
        explorer
    }

    fn collapsed_explorer(paths: &[&str]) -> Explorer {
        let mut root = Node::default();
        for path in paths {
            root.insert(path);
        }
        let mut explorer = Explorer {
            root,
            ..Explorer::default()
        };
        explorer.rebuild_visible(None);
        explorer
    }

    fn labels(explorer: &Explorer) -> Vec<&str> {
        explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect()
    }

    #[test]
    fn expand_all_opens_every_folder_below_the_selection() {
        let mut explorer = collapsed_explorer(&["src/ui/diff.rs", "src/main.rs", "README.md"]);
        assert_eq!(labels(&explorer), vec!["src", "README.md"]);

        explorer.expand_all("src");
        assert_eq!(
            labels(&explorer),
            vec!["src", "ui", "diff.rs", "main.rs", "README.md"]
        );
    }

    #[test]
    fn reveal_expands_the_parents_and_selects_the_path() {
        let mut explorer = collapsed_explorer(&["src/ui/diff.rs", "README.md"]);
        explorer.reveal("src/ui/diff.rs");

        assert_eq!(
            explorer.selected_entry().map(|entry| entry.path.as_str()),
            Some("src/ui/diff.rs")
        );
        assert!(labels(&explorer).contains(&"diff.rs"));
    }

    #[test]
    fn collapse_all_closes_every_folder_below_the_selection() {
        let mut explorer = collapsed_explorer(&["src/ui/diff.rs", "src/main.rs"]);
        explorer.expand_all("src");
        assert_eq!(labels(&explorer), vec!["src", "ui", "diff.rs", "main.rs"]);

        explorer.collapse_all("src");
        assert_eq!(labels(&explorer), vec!["src"]);
        assert!(!explorer.is_expanded("src"));
    }

    #[test]
    fn rebasing_expanded_paths_keeps_the_subtree_open() {
        let mut explorer = collapsed_explorer(&["src/ui/diff.rs"]);
        explorer.expand_all("src");
        explorer.rebase("src", "lib");

        assert!(!explorer.is_expanded("src"));
        assert!(explorer.is_expanded("lib"));
        assert!(explorer.is_expanded("lib/ui"));
    }

    #[test]
    fn expanding_opens_one_level_and_then_steps_into_the_folder() {
        let mut explorer = collapsed_explorer(&["src/ui/diff.rs", "src/main.rs", "README.md"]);
        assert_eq!(labels(&explorer), vec!["src", "README.md"]);

        explorer.expand_selected();
        assert_eq!(labels(&explorer), vec!["src", "ui", "main.rs", "README.md"]);
        assert!(explorer.is_expanded("src"));
        assert!(!explorer.is_expanded("src/ui"));
        assert_eq!(explorer.selected_entry().unwrap().path, "src");

        explorer.expand_selected();
        assert_eq!(explorer.selected_entry().unwrap().path, "src/ui");

        explorer.expand_selected();
        assert_eq!(
            labels(&explorer),
            vec!["src", "ui", "diff.rs", "main.rs", "README.md"]
        );
    }

    #[test]
    fn collapsing_moves_back_through_the_parent_folders() {
        let mut explorer = collapsed_explorer(&["src/ui/diff.rs", "src/main.rs"]);
        explorer.expand_all("src");
        explorer.selected = explorer
            .visible
            .iter()
            .position(|entry| entry.path == "src/ui/diff.rs")
            .expect("diff.rs");

        explorer.collapse_selected();
        assert_eq!(explorer.selected_entry().unwrap().path, "src/ui");
        assert!(explorer.is_expanded("src/ui"));

        explorer.collapse_selected();
        assert_eq!(explorer.selected_entry().unwrap().path, "src/ui");
        assert!(!explorer.is_expanded("src/ui"));

        explorer.collapse_selected();
        assert_eq!(explorer.selected_entry().unwrap().path, "src");
        assert!(explorer.is_expanded("src"));

        explorer.collapse_selected();
        assert_eq!(explorer.selected_entry().unwrap().path, "src");
        assert!(!explorer.is_expanded("src"));
    }

    #[test]
    fn right_on_a_file_leaves_the_selection_alone() {
        let mut explorer = collapsed_explorer(&["README.md"]);
        explorer.selected = 0;
        explorer.expand_selected();
        assert_eq!(explorer.selected_entry().unwrap().path, "README.md");
    }

    #[test]
    fn plain_directories_are_listed_without_git() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");
        std::fs::write(dir.path().join("README.md"), "# hi\n").expect("file");
        std::fs::create_dir_all(dir.path().join(".git")).expect("mkdir");

        let repo = crate::git::Repo::plain(dir.path()).expect("plain repo");
        let mut explorer = Explorer::load(&repo).expect("explorer");
        let labels: Vec<_> = explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(labels, vec!["src", "README.md"]);

        explorer.selected = 0;
        explorer.toggle_selected();
        let labels: Vec<_> = explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(labels, vec!["src", "main.rs", "README.md"]);
    }

    #[test]
    fn starts_with_every_directory_collapsed() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path().join("src/ui")).expect("mkdir");
        std::fs::write(dir.path().join("src/main.rs"), "fn main() {}\n").expect("file");
        std::fs::write(dir.path().join("src/ui/diff.rs"), "fn diff() {}\n").expect("file");

        let repo = crate::git::Repo::plain(dir.path()).expect("plain repo");
        let explorer = Explorer::load(&repo).expect("explorer");
        let labels: Vec<_> = explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(labels, vec!["src"]);
    }

    #[test]
    fn flattens_directories_before_files() {
        let explorer = explorer(&["src/main.rs", "README.md", "src/ui/diff.rs"]);

        let labels: Vec<_> = explorer
            .visible
            .iter()
            .map(|entry| format!("{}{}", "  ".repeat(entry.depth), entry.name))
            .collect();
        assert_eq!(
            labels,
            vec!["src", "  ui", "    diff.rs", "  main.rs", "README.md"]
        );
    }

    #[test]
    fn collapsing_a_directory_hides_its_children() {
        let mut explorer = explorer(&["src/main.rs", "README.md", "src/ui/diff.rs"]);
        explorer.selected = 0;
        explorer.toggle_selected();

        let labels: Vec<_> = explorer
            .visible
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(labels, vec!["src", "README.md"]);
    }

    #[test]
    fn selection_moves_and_stays_within_bounds() {
        let mut explorer = explorer(&["src/main.rs", "README.md"]);
        explorer.select_last();
        assert_eq!(explorer.selected_entry().unwrap().name, "README.md");

        explorer.move_selection(10);
        assert_eq!(explorer.selected_entry().unwrap().name, "README.md");

        explorer.select_first();
        assert_eq!(explorer.selected_entry().unwrap().name, "src");
    }
}
