pub mod add;
pub mod archive;
pub mod doctor;
pub mod list;
pub mod path;
pub mod rm;
pub mod sync;
pub mod tag;

use zhop_core::resolve::home_dir;

/// Remove a bookmark's managed symlink, if it has one. Never fails the
/// calling command: a bookmark that was just removed or archived stays so.
pub fn drop_managed_link(sync_dir_setting: &str, name: &str) {
    let result = home_dir().and_then(|home| {
        let dir = zhop_core::sync::resolve_sync_dir(sync_dir_setting, &home)?;
        zhop_core::sync::remove_managed_link(&dir, name)
    });
    if let Err(err) = result {
        eprintln!("zhop: warning: could not remove the symlink for '{name}': {err}");
    }
}
