use zhop_core::error::{HopError, Result};
use zhop_core::store::StoreFile;

pub fn run(store: &StoreFile, name: &str) -> Result<()> {
    store.update(|s| {
        if s.bookmarks.remove(name).is_none() {
            return Err(HopError::NotFound(name.to_string()));
        }
        super::drop_managed_link(&s.sync_dir, name);
        Ok(())
    })?;

    println!("Removed '{name}'");
    Ok(())
}
