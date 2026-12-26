//! In-memory ordered playlist: no background scan, persistence, or network access.
use std::path::PathBuf;
pub const MAX_QUEUE: usize = 512;

#[derive(Default, Debug)]
pub struct Queue {
    pub paths: Vec<PathBuf>,
    pub index: Option<usize>,
}
impl Queue {
    pub fn add(&mut self, paths: Vec<PathBuf>) {
        self.paths.extend(
            paths
                .into_iter()
                .take(MAX_QUEUE.saturating_sub(self.paths.len())),
        );
        if self.index.is_none() && !self.paths.is_empty() {
            self.index = Some(0);
        }
    }
    pub fn replace(&mut self, paths: Vec<PathBuf>) {
        self.paths.clear();
        self.index = None;
        self.add(paths);
    }
    pub fn select(&mut self, i: usize) -> Option<PathBuf> {
        let path = self.paths.get(i)?.clone();
        self.index = Some(i);
        Some(path)
    }
    pub fn current(&self) -> Option<PathBuf> {
        self.index.and_then(|i| self.paths.get(i).cloned())
    }
    pub fn next(&mut self) -> Option<PathBuf> {
        let i = self.index.map_or(Some(0), |i| i.checked_add(1))?;
        self.select(i)
    }
    pub fn prev(&mut self) -> Option<PathBuf> {
        self.select(self.index?.checked_sub(1)?)
    }
    pub fn remove(&mut self, i: usize) {
        if i >= self.paths.len() {
            return;
        }
        self.paths.remove(i);
        self.index = if self.paths.is_empty() {
            None
        } else {
            self.index.map(|current| {
                if current > i {
                    current - 1
                } else {
                    current.min(self.paths.len() - 1)
                }
            })
        };
    }
    pub fn labels(&self) -> Vec<String> {
        self.paths
            .iter()
            .map(|p| {
                p.file_name()
                    .unwrap_or(p.as_os_str())
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn p(s: &str) -> PathBuf {
        PathBuf::from(s)
    }
    #[test]
    fn selection_and_bounds() {
        let mut q = Queue::default();
        assert_eq!(q.next(), None);
        q.add(vec![p("a"), p("b"), p("c")]);
        assert_eq!(q.current(), Some(p("a")));
        assert_eq!(q.prev(), None);
        assert_eq!(q.next(), Some(p("b")));
        assert_eq!(q.next(), Some(p("c")));
        assert_eq!(q.next(), None);
        assert_eq!(q.current(), Some(p("c")));
        assert_eq!(q.select(99), None);
        assert_eq!(q.prev(), Some(p("b")));
    }
    #[test]
    fn removal_keeps_selected_identity_or_fallback() {
        let mut q = Queue::default();
        q.add(vec![p("a"), p("b"), p("c"), p("d")]);
        q.select(2);
        q.remove(0);
        assert_eq!(q.current(), Some(p("c")));
        assert_eq!(q.index, Some(1));
        q.remove(1);
        assert_eq!(q.current(), Some(p("d")));
        q.remove(1);
        assert_eq!(q.current(), Some(p("b")));
        q.remove(0);
        assert_eq!(q.current(), None);
        assert_eq!(q.index, None);
    }
    #[test]
    fn replace_and_cap() {
        let mut q = Queue::default();
        q.add(vec![p("t"); MAX_QUEUE + 5]);
        q.add(vec![p("s")]);
        assert_eq!(q.paths.len(), MAX_QUEUE);
        q.select(123);
        q.replace(vec![p("new")]);
        assert_eq!(q.index, Some(0));
        assert_eq!(q.labels(), vec!["new"]);
        q.replace(vec![]);
        assert!(q.paths.is_empty());
        assert_eq!(q.index, None);
    }
}
