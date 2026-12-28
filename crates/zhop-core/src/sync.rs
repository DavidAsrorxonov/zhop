//! Symlink sync engine

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{HopError, Result};
use crate::model::Store;
use crate::name::validate as validate_name;
use crate::resolve::expand_tilde;
use crate::store::write_synced;

/// Manifest file inside `sync_dir`: which links zhop created.
pub const MANIFEST_FILE: &str = ".zhop-managed";
const MANIFEST_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u32,
    #[serde(default)]
    pub links: BTreeMap<String, PathBuf>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            version: MANIFEST_VERSION,
            links: BTreeMap::new(),
        }
    }
}

impl Manifest {
    /// A missing manifest (or missing `sync_dir`) is an empty manifest.
    pub fn load(sync_dir: &Path) -> Result<Self> {
        let text = match fs::read_to_string(sync_dir.join(MANIFEST_FILE)) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let manifest: Manifest = serde_json::from_str(&text)?;
        if manifest.version > MANIFEST_VERSION {
            return Err(HopError::UnsupportedVersion {
                found: manifest.version,
                supported: MANIFEST_VERSION,
            });
        }
        Ok(manifest)
    }

    /// Atomic save: temp file -> fsync -> rename.
    fn save(&self, sync_dir: &Path) -> Result<()> {
        let path = sync_dir.join(MANIFEST_FILE);
        let tmp = sync_dir.join(format!("{MANIFEST_FILE}.tmp.{}", std::process::id()));

        let mut json = serde_json::to_string_pretty(self)?;
        json.push('\n');

        if let Err(e) = write_synced(&tmp, json.as_bytes()) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            return Err(e.into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Create {
        name: String,
        target: PathBuf,
    },
    Update {
        name: String,
        target: PathBuf,
    },
    /// Managed link whose bookmark is gone or archived (only with `--prune`).
    Remove {
        name: String,
    },
    /// Same, but `--prune` was not given: reported only.
    Stale {
        name: String,
    },
    /// Something zhop refuses to touch.
    Conflict {
        name: String,
        reason: String,
    },
}

/// Expand `~` in the configured `sync_dir`; it must end up absolute.
pub fn resolve_sync_dir(configured: &str, home: &Path) -> Result<PathBuf> {
    let dir = expand_tilde(configured, home);
    if !dir.is_absolute() {
        return Err(HopError::SyncConflict {
            path: dir,
            reason: "sync_dir must be an absolute path or start with ~".to_string(),
        });
    }
    Ok(dir)
}

/// `sync_dir/name`, but only if `name` is exactly one plain path component.
/// Guarantees zhop never touches anything outside `sync_dir`, even if a
/// hand-edited file contains a name like `../x`.
fn link_path(sync_dir: &Path, name: &str) -> Option<PathBuf> {
    let mut components = Path::new(name).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(part)), None) if part == name => Some(sync_dir.join(part)),
        _ => None,
    }
}

/// Decide what to do. Reads the filesystem but changes nothing.
pub fn plan(store: &Store, sync_dir: &Path, prune: bool) -> Result<Vec<Action>> {
    if sync_dir.exists() && !sync_dir.is_dir() {
        return Err(HopError::SyncConflict {
            path: sync_dir.to_path_buf(),
            reason: "sync_dir exists but is not a directory".to_string(),
        });
    }

    let manifest = Manifest::load(sync_dir)?;
    let mut actions = Vec::new();

    for (name, bookmark) in store.bookmarks.iter().filter(|(_, b)| !b.archived) {
        if let Err(err) = validate_name(name) {
            actions.push(Action::Conflict {
                name: name.clone(),
                reason: format!("invalid name: {err}"),
            });
            continue;
        }
        if !bookmark.path.is_dir() {
            actions.push(Action::Conflict {
                name: name.clone(),
                reason: format!(
                    "target directory does not exist: {}",
                    bookmark.path.display()
                ),
            });
            continue;
        }

        let link = sync_dir.join(name);
        match fs::symlink_metadata(&link) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => actions.push(Action::Create {
                name: name.clone(),
                target: bookmark.path.clone(),
            }),
            Err(e) => return Err(e.into()),
            Ok(meta) if meta.file_type().is_symlink() => {
                let current = fs::read_link(&link)?;
                if current == bookmark.path {
                    // Already correct (ours or not): nothing to do.
                } else if manifest.links.contains_key(name) {
                    actions.push(Action::Update {
                        name: name.clone(),
                        target: bookmark.path.clone(),
                    });
                } else {
                    actions.push(Action::Conflict {
                        name: name.clone(),
                        reason: format!(
                            "a symlink not managed by zhop already points to {}",
                            current.display()
                        ),
                    });
                }
            }
            Ok(meta) => {
                let kind = if meta.is_dir() { "directory" } else { "file" };
                actions.push(Action::Conflict {
                    name: name.clone(),
                    reason: format!("a real {kind} already exists here; zhop never overwrites it"),
                });
            }
        }
    }

    // Managed links whose bookmark is gone or archived.
    for name in manifest.links.keys() {
        let active = store.bookmarks.get(name).is_some_and(|b| !b.archived);
        if active {
            continue;
        }
        if link_path(sync_dir, name).is_none() {
            actions.push(Action::Conflict {
                name: name.clone(),
                reason: "unsafe name in manifest; ignoring it".to_string(),
            });
        } else if prune {
            actions.push(Action::Remove { name: name.clone() });
        } else {
            actions.push(Action::Stale { name: name.clone() });
        }
    }

    Ok(actions)
}

/// Carry out a plan, then save the manifest if it changed.
pub fn apply(actions: &[Action], sync_dir: &Path) -> Result<()> {
    let mut manifest = Manifest::load(sync_dir)?;
    let before = manifest.clone();

    for action in actions {
        match action {
            Action::Create { name, target } | Action::Update { name, target } => {
                let link = require_link(sync_dir, name)?;
                fs::create_dir_all(sync_dir)?;
                replace_symlink(target, &link, sync_dir)?;
                manifest.links.insert(name.clone(), target.clone());
            }
            Action::Remove { name } => {
                let link = require_link(sync_dir, name)?;
                remove_if_symlink(&link)?;
                manifest.links.remove(name);
            }
            Action::Stale { .. } | Action::Conflict { .. } => {}
        }
    }

    if manifest != before {
        fs::create_dir_all(sync_dir)?;
        manifest.save(sync_dir)?;
    }
    Ok(())
}

/// Remove one managed link (used by `rm` and `archive`). Returns whether
/// the name was managed. Links zhop didn't create are never touched.
pub fn remove_managed_link(sync_dir: &Path, name: &str) -> Result<bool> {
    let mut manifest = Manifest::load(sync_dir)?;
    if !manifest.links.contains_key(name) {
        return Ok(false);
    }
    if let Some(link) = link_path(sync_dir, name) {
        remove_if_symlink(&link)?;
    }
    manifest.links.remove(name);
    manifest.save(sync_dir)?;
    Ok(true)
}

fn require_link(sync_dir: &Path, name: &str) -> Result<PathBuf> {
    link_path(sync_dir, name).ok_or_else(|| HopError::SyncConflict {
        path: sync_dir.join(name),
        reason: "refusing to touch a path outside sync_dir".to_string(),
    })
}

/// Atomically (re)point `link` at `target`: build a temp symlink, then
/// rename it over the old one.
fn replace_symlink(target: &Path, link: &Path, sync_dir: &Path) -> io::Result<()> {
    let tmp = sync_dir.join(format!(".zhop-tmp-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    symlink(target, &tmp)?;
    if let Err(e) = fs::rename(&tmp, link) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

/// Delete `link` only if it is a symlink. A real file or directory that
/// replaced it is left alone; a missing link is fine.
fn remove_if_symlink(link: &Path) -> io::Result<()> {
    match fs::symlink_metadata(link) {
        Ok(meta) if meta.file_type().is_symlink() => fs::remove_file(link),
        Ok(_) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{now_utc, Bookmark};
    use tempfile::{tempdir, TempDir};

    struct Fixture {
        _tmp: TempDir,
        root: PathBuf,
        hub: PathBuf,
    }

    /// Target dirs t-a, t-b, t-c under `root`; the hub does not exist yet.
    fn fixture() -> Fixture {
        let tmp = tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        for dir in ["t-a", "t-b", "t-c"] {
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

    #[test]
    fn creates_links_and_manifest() {
        let fx = fixture();
        let store = store_of(vec![
            ("proj-a", fx.root.join("t-a"), false),
            ("proj-b", fx.root.join("t-b"), false),
        ]);

        let actions = plan(&store, &fx.hub, false).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::Create {
                    name: "proj-a".into(),
                    target: fx.root.join("t-a")
                },
                Action::Create {
                    name: "proj-b".into(),
                    target: fx.root.join("t-b")
                },
            ]
        );

        apply(&actions, &fx.hub).unwrap();
        assert_eq!(
            fs::read_link(fx.hub.join("proj-a")).unwrap(),
            fx.root.join("t-a")
        );
        assert_eq!(Manifest::load(&fx.hub).unwrap().links.len(), 2);
        assert!(plan(&store, &fx.hub, false).unwrap().is_empty());
    }

    #[test]
    fn updates_managed_link_when_target_changes() {
        let fx = fixture();
        let mut store = store_of(vec![("proj-a", fx.root.join("t-a"), false)]);
        apply(&plan(&store, &fx.hub, false).unwrap(), &fx.hub).unwrap();

        store.bookmarks.get_mut("proj-a").unwrap().path = fx.root.join("t-c");
        let actions = plan(&store, &fx.hub, false).unwrap();
        assert_eq!(
            actions,
            vec![Action::Update {
                name: "proj-a".into(),
                target: fx.root.join("t-c")
            }]
        );

        apply(&actions, &fx.hub).unwrap();
        assert_eq!(
            fs::read_link(fx.hub.join("proj-a")).unwrap(),
            fx.root.join("t-c")
        );
        assert_eq!(
            Manifest::load(&fx.hub).unwrap().links["proj-a"],
            fx.root.join("t-c")
        );
    }

    #[test]
    fn never_overwrites_real_directory_or_file() {
        let fx = fixture();
        fs::create_dir_all(fx.hub.join("proj-a")).unwrap();
        fs::write(fx.hub.join("proj-b"), "keep me").unwrap();
        let store = store_of(vec![
            ("proj-a", fx.root.join("t-a"), false),
            ("proj-b", fx.root.join("t-b"), false),
        ]);

        let actions = plan(&store, &fx.hub, false).unwrap();
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().all(|a| matches!(a, Action::Conflict { .. })));

        apply(&actions, &fx.hub).unwrap();
        assert!(fs::symlink_metadata(fx.hub.join("proj-a"))
            .unwrap()
            .file_type()
            .is_dir());
        assert_eq!(
            fs::read_to_string(fx.hub.join("proj-b")).unwrap(),
            "keep me"
        );
        assert!(!fx.hub.join(MANIFEST_FILE).exists());
    }

    #[test]
    fn foreign_symlink_conflicts_unless_already_correct() {
        let fx = fixture();
        fs::create_dir_all(&fx.hub).unwrap();
        symlink(fx.root.join("t-c"), fx.hub.join("proj-a")).unwrap(); // wrong target
        symlink(fx.root.join("t-b"), fx.hub.join("proj-b")).unwrap(); // already right
        let store = store_of(vec![
            ("proj-a", fx.root.join("t-a"), false),
            ("proj-b", fx.root.join("t-b"), false),
        ]);

        let actions = plan(&store, &fx.hub, false).unwrap();
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], Action::Conflict { name, .. } if name == "proj-a"));
    }

    #[test]
    fn prune_removes_only_managed_stale_links() {
        let fx = fixture();
        let both = store_of(vec![
            ("proj-a", fx.root.join("t-a"), false),
            ("proj-b", fx.root.join("t-b"), false),
        ]);
        apply(&plan(&both, &fx.hub, false).unwrap(), &fx.hub).unwrap();
        symlink(fx.root.join("t-c"), fx.hub.join("hand")).unwrap(); // user's own link

        // proj-a is archived, proj-b was removed.
        let after = store_of(vec![("proj-a", fx.root.join("t-a"), true)]);

        let actions = plan(&after, &fx.hub, false).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::Stale {
                    name: "proj-a".into()
                },
                Action::Stale {
                    name: "proj-b".into()
                },
            ]
        );
        apply(&actions, &fx.hub).unwrap();
        assert!(fs::symlink_metadata(fx.hub.join("proj-a")).is_ok());

        let actions = plan(&after, &fx.hub, true).unwrap();
        assert_eq!(
            actions,
            vec![
                Action::Remove {
                    name: "proj-a".into()
                },
                Action::Remove {
                    name: "proj-b".into()
                },
            ]
        );
        apply(&actions, &fx.hub).unwrap();
        assert!(fs::symlink_metadata(fx.hub.join("proj-a")).is_err());
        assert!(fs::symlink_metadata(fx.hub.join("proj-b")).is_err());
        assert!(fs::symlink_metadata(fx.hub.join("hand")).is_ok());
        assert!(Manifest::load(&fx.hub).unwrap().links.is_empty());
    }

    #[test]
    fn missing_target_is_a_conflict() {
        let fx = fixture();
        let store = store_of(vec![("proj-a", fx.root.join("gone"), false)]);
        let actions = plan(&store, &fx.hub, false).unwrap();
        assert!(matches!(&actions[..], [Action::Conflict { .. }]));
    }

    #[test]
    fn unsafe_manifest_names_never_escape_sync_dir() {
        let fx = fixture();
        fs::create_dir_all(&fx.hub).unwrap();
        let victim = fx.root.join("victim");
        symlink(fx.root.join("t-a"), &victim).unwrap();
        fs::write(
            fx.hub.join(MANIFEST_FILE),
            r#"{"version":1,"links":{"../victim":"/x"}}"#,
        )
        .unwrap();

        let actions = plan(&Store::default(), &fx.hub, true).unwrap();
        assert!(matches!(&actions[..], [Action::Conflict { .. }]));
        apply(&actions, &fx.hub).unwrap();
        assert!(fs::symlink_metadata(&victim).is_ok());

        assert!(remove_managed_link(&fx.hub, "../victim").unwrap());
        assert!(fs::symlink_metadata(&victim).is_ok());
    }

    #[test]
    fn remove_managed_link_only_touches_managed_links() {
        let fx = fixture();
        let store = store_of(vec![("proj-a", fx.root.join("t-a"), false)]);
        apply(&plan(&store, &fx.hub, false).unwrap(), &fx.hub).unwrap();
        symlink(fx.root.join("t-c"), fx.hub.join("hand")).unwrap();

        assert!(remove_managed_link(&fx.hub, "proj-a").unwrap());
        assert!(fs::symlink_metadata(fx.hub.join("proj-a")).is_err());

        assert!(!remove_managed_link(&fx.hub, "hand").unwrap());
        assert!(fs::symlink_metadata(fx.hub.join("hand")).is_ok());
        assert!(!remove_managed_link(&fx.hub, "unknown").unwrap());
        assert!(Manifest::load(&fx.hub).unwrap().links.is_empty());
    }

    #[test]
    fn resolve_sync_dir_cases() {
        let home = Path::new("/Users/alice");
        assert_eq!(
            resolve_sync_dir("~/zhop", home).unwrap(),
            PathBuf::from("/Users/alice/zhop")
        );
        assert_eq!(
            resolve_sync_dir("/srv/hub", home).unwrap(),
            PathBuf::from("/srv/hub")
        );
        assert!(matches!(
            resolve_sync_dir("zhop", home),
            Err(HopError::SyncConflict { .. })
        ));
    }

    #[test]
    fn sync_dir_that_is_a_file_is_an_error() {
        let fx = fixture();
        fs::write(&fx.hub, "not a directory").unwrap();
        assert!(matches!(
            plan(&Store::default(), &fx.hub, false),
            Err(HopError::SyncConflict { .. })
        ));
    }

    #[test]
    fn invalid_bookmark_names_are_conflicts() {
        let fx = fixture();
        let store = store_of(vec![
            ("Bad Name", fx.root.join("t-a"), false),
            ("list", fx.root.join("t-b"), false),
        ]);
        let actions = plan(&store, &fx.hub, false).unwrap();
        assert_eq!(actions.len(), 2);
        assert!(actions.iter().all(|a| matches!(a, Action::Conflict { .. })));
    }
}
