use std::collections::btree_map::Entry;
use std::env;

use zhop_core::error::{HopError, Result};
use zhop_core::model::{now_utc, Bookmark};
use zhop_core::resolve::{home_dir, normalize_target};
use zhop_core::store::StoreFile;

pub fn run(
    store: &StoreFile,
    name: &str,
    path: &str,
    force: bool,
    keep_symlinks: bool,
) -> Result<()> {
    let cwd = env::current_dir()?;
    let home = home_dir()?;
    let target = normalize_target(path, &cwd, &home, keep_symlinks)?;

    store.update(|s| match s.bookmarks.entry(name.to_string()) {
        Entry::Occupied(_) if !force => Err(HopError::AlreadyExists(name.to_string())),
        Entry::Occupied(mut entry) => {
            let bookmark = entry.get_mut();
            bookmark.path = target.clone();
            bookmark.archived = false;
            Ok(())
        }
        Entry::Vacant(entry) => {
            entry.insert(Bookmark::new(target.clone(), now_utc()));
            Ok(())
        }
    })?;

    println!("Added '{name}' -> {}", target.display());
    Ok(())
}
