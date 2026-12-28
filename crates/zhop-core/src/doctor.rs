//! Health checks for the bookmark store and the sync hub (`zhop doctor`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::error::Result;
use crate::model::Store;
use crate::name::validate as validate_name;
use crate::sync::{self, Action, MANIFEST_FILE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Warning,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub subject: String,
    pub message: String,
}

impl Finding {
    pub fn error(subject: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Error,
            subject: subject.into(),
            message: message.into(),
        }
    }

    pub fn warning(subject: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            severity: Severity::Warning,
            subject: subject.into(),
            message: message.into(),
        }
    }
}

/// Check the store and the sync hub when `sync_dir` is given.
/// Reads the filesystem but never changes anything.
pub fn check(store: &Store, sync_dir: Option<&Path>) -> Result<Vec<Finding>> {
    let mut findings = Vec::new();
    let mut bad: BTreeSet<&str> = BTreeSet::new();

    for (name, bookmark) in &store.bookmarks {
        if let Err(err) = validate_name(name) {
            findings.push(Finding::error(name, format!("invalid name: {err}")));
            bad.insert(name.as_str());
        }
        if !bookmark.path.is_absolute() {
            findings.push(Finding::error(
                name,
                format!("path is not absolute: {}", bookmark.path.display()),
            ));
            bad.insert(name.as_str());
        } else if !bookmark.path.is_dir() {
            let message = format!("target directory is missing: {}", bookmark.path.display());
            findings.push(if bookmark.archived {
                Finding::warning(name, message)
            } else {
                Finding::error(name, message)
            });
            bad.insert(name.as_str());
        }
    }

    // Two active names for one directory is legal but usually a mistake.
    let mut by_path: BTreeMap<&Path, Vec<&str>> = BTreeMap::new();
    for (name, bookmark) in store.bookmarks.iter().filter(|(_, b)| !b.archived) {
        by_path
            .entry(bookmark.path.as_path())
            .or_default()
            .push(name.as_str());
    }
    for (path, names) in by_path {
        if names.len() > 1 {
            findings.push(Finding::warning(
                names.join(", "),
                format!("all point to {}", path.display()),
            ));
        }
    }

    if let Some(dir) = sync_dir {
        findings.extend(sync_findings(store, dir, &bad)?);
    }
    Ok(findings)
}

fn sync_findings(store: &Store, sync_dir: &Path, bad: &BTreeSet<&str>) -> Result<Vec<Finding>> {
    if sync_dir.exists() && !sync_dir.is_dir() {
        return Ok(vec![Finding::error(
            "sync",
            format!(
                "sync_dir exists but is not a directory: {}",
                sync_dir.display()
            ),
        )]);
    }
    // Only check links once the user has run `zhop sync` at least once.
    if !sync_dir.join(MANIFEST_FILE).exists() {
        return Ok(Vec::new());
    }

    let mut findings = Vec::new();
    for action in sync::plan(store, sync_dir, false)? {
        match action {
            Action::Conflict { name, reason } => {
                if !bad.contains(name.as_str()) {
                    findings.push(Finding::error(name, format!("sync conflict: {reason}")));
                }
            }
            Action::Stale { name } => findings.push(Finding::warning(
                name,
                "managed symlink has no active bookmark; run `zhop sync --prune`",
            )),
            Action::Create { name, .. } => findings.push(Finding::warning(
                name,
                "no symlink in the sync directory yet; run `zhop sync`",
            )),
            Action::Update { name, .. } => findings.push(Finding::warning(
                name,
                "symlink points to an old location; run `zhop sync`",
            )),
            Action::Remove { .. } => {} // only planned with --prune
        }
    }
    findings.extend(broken_links(sync_dir)?);
    Ok(findings)
}

/// Dangling symlinks in the hub, whoever created them (dot-files skipped).
fn broken_links(sync_dir: &Path) -> Result<Vec<Finding>> {
    let mut broken = Vec::new();
    for entry in fs::read_dir(sync_dir)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with('.') {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.file_type().is_symlink() && !path.exists() {
            let target = fs::read_link(&path)
                .map(|t| t.display().to_string())
                .unwrap_or_default();
            broken.push(Finding::warning(
                name,
                format!("broken symlink -> {target}"),
            ));
        }
    }
    broken.sort_by(|a, b| a.subject.cmp(&b.subject));
    Ok(broken)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{now_utc, Bookmark};
    use std::path::PathBuf;
    use tempfile::{tempdir, TempDir};

    struct Fixture {
        _tmp: TempDir,
        root: PathBuf,
        hub: PathBuf,
    }

    fn fixture() -> Fixture {
        let tmp = tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        for dir in ["t-a", "t-b"] {
            fs::create_dir(root.join(dir)).unwrap();
        }
        let hub = root.join("hub");
        Fixture {
            _tmp: tmp,
            root,
            hub,
        }
    }

    fn store_of(entries: Vec<(&str, PathBuf, bool)>) -> Store {
        let mut store = Store::default();
        for (name, path, archived) in entries {
            let mut bookmark = Bookmark::new(path, now_utc());
            bookmark.archived = archived;
            store.bookmarks.insert(name.to_string(), bookmark);
        }
        store
    }

    fn has(findings: &[Finding], subject: &str, severity: Severity, needle: &str) -> bool {
        findings
            .iter()
            .any(|f| f.subject == subject && f.severity == severity && f.message.contains(needle))
    }

    fn sync_now(store: &Store, hub: &Path) {
        sync::apply(&sync::plan(store, hub, false).unwrap(), hub).unwrap();
    }

    #[test]
    fn healthy_store_has_no_findings() {
        let fx = fixture();
        let store = store_of(vec![
            ("a", fx.root.join("t-a"), false),
            ("b", fx.root.join("t-b"), false),
        ]);
        assert!(check(&store, None).unwrap().is_empty());
        assert!(check(&store, Some(&fx.hub)).unwrap().is_empty());
    }

    #[test]
    fn reports_invalid_names_and_missing_targets() {
        let fx = fixture();
        let store = store_of(vec![
            ("Bad Name", fx.root.join("t-a"), false),
            ("gone", fx.root.join("missing"), false),
            ("parked", fx.root.join("missing"), true),
        ]);
        let findings = check(&store, None).unwrap();

        assert!(has(&findings, "Bad Name", Severity::Error, "invalid name"));
        assert!(has(
            &findings,
            "gone",
            Severity::Error,
            "target directory is missing"
        ));
        assert!(has(
            &findings,
            "parked",
            Severity::Warning,
            "target directory is missing"
        ));
    }

    #[test]
    fn reports_relative_paths() {
        let store = store_of(vec![("a", PathBuf::from("relative/dir"), false)]);
        let findings = check(&store, None).unwrap();
        assert!(has(&findings, "a", Severity::Error, "not absolute"));
    }

    #[test]
    fn reports_duplicate_active_paths_only() {
        let fx = fixture();
        let store = store_of(vec![
            ("a", fx.root.join("t-a"), false),
            ("b", fx.root.join("t-a"), false),
            ("c", fx.root.join("t-a"), true), // archived: ignored
        ]);
        let findings = check(&store, None).unwrap();
        assert_eq!(findings.len(), 1);
        assert!(has(&findings, "a, b", Severity::Warning, "all point to"));
    }

    #[test]
    fn sync_checks_only_run_after_first_sync() {
        let fx = fixture();
        fs::create_dir_all(&fx.hub).unwrap(); // hub exists, but zhop never synced
        let mut store = store_of(vec![("a", fx.root.join("t-a"), false)]);
        assert!(check(&store, Some(&fx.hub)).unwrap().is_empty());

        sync_now(&store, &fx.hub);
        assert!(check(&store, Some(&fx.hub)).unwrap().is_empty());

        store.bookmarks.insert(
            "b".to_string(),
            Bookmark::new(fx.root.join("t-b"), now_utc()),
        );
        let findings = check(&store, Some(&fx.hub)).unwrap();
        assert!(has(&findings, "b", Severity::Warning, "zhop sync"));
    }

    #[test]
    fn reports_stale_and_broken_links_after_sync() {
        let fx = fixture();
        let mut store = store_of(vec![
            ("a", fx.root.join("t-a"), false),
            ("b", fx.root.join("t-b"), false),
        ]);
        sync_now(&store, &fx.hub);

        store.bookmarks.get_mut("a").unwrap().archived = true; // stale link
        fs::remove_dir(fx.root.join("t-b")).unwrap(); // b's target vanishes

        let findings = check(&store, Some(&fx.hub)).unwrap();
        assert!(has(&findings, "a", Severity::Warning, "--prune"));
        assert!(has(
            &findings,
            "b",
            Severity::Error,
            "target directory is missing"
        ));
        assert!(has(&findings, "b", Severity::Warning, "broken symlink"));
    }

    #[test]
    fn reports_sync_conflicts() {
        let fx = fixture();
        let only_b = store_of(vec![("b", fx.root.join("t-b"), false)]);
        sync_now(&only_b, &fx.hub); // creates the manifest
        fs::create_dir(fx.hub.join("a")).unwrap(); // a real directory blocks "a"

        let store = store_of(vec![
            ("a", fx.root.join("t-a"), false),
            ("b", fx.root.join("t-b"), false),
        ]);
        let findings = check(&store, Some(&fx.hub)).unwrap();
        assert!(has(&findings, "a", Severity::Error, "sync conflict"));
    }

    #[test]
    fn sync_dir_that_is_a_file_is_an_error() {
        let fx = fixture();
        fs::write(&fx.hub, "not a directory").unwrap();
        let findings = check(&Store::default(), Some(&fx.hub)).unwrap();
        assert!(has(&findings, "sync", Severity::Error, "not a directory"));
    }
}
