use zhop_core::error::{HopError, Result};
use zhop_core::store::StoreFile;

/// Archive (`true`) or unarchive (`false`) a bookmark. Idempotent.
pub fn set(store: &StoreFile, name: &str, archived: bool) -> Result<()> {
    store.update(|s| {
        let bookmark = s
            .bookmarks
            .get_mut(name)
            .ok_or_else(|| HopError::NotFound(name.to_string()))?;
        bookmark.archived = archived;
        if archived {
            super::drop_managed_link(&s.sync_dir, name);
        }

        Ok(())
    })?;

    let verb = if archived { "Archived" } else { "Unarchived" };
    println!("{verb} '{name}'");
    Ok(())
}
