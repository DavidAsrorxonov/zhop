use zhop_core::error::{HopError, Result};
use zhop_core::resolve::home_dir;
use zhop_core::store::StoreFile;
use zhop_core::sync::{self, Action};

pub fn run(store: &StoreFile, dry_run: bool, prune: bool) -> Result<()> {
    let home = home_dir()?;

    let (actions, sync_dir) = store.locked(|data| {
        let sync_dir = sync::resolve_sync_dir(&data.sync_dir, &home)?;
        let actions = sync::plan(data, &sync_dir, prune)?;
        if !dry_run {
            sync::apply(&actions, &sync_dir)?;
        }
        Ok((actions, sync_dir))
    })?;

    print_report(&actions, dry_run);

    let conflicts = actions
        .iter()
        .filter(|a| matches!(a, Action::Conflict { .. }))
        .count();

    if conflicts > 0 {
        return Err(HopError::SyncConflict {
            path: sync_dir,
            reason: format!("{conflicts} conflict(s); nothing was overwritten"),
        });
    }
    Ok(())
}

fn print_report(actions: &[Action], dry_run: bool) {
    if dry_run {
        println!("Dry run: no changes made.");
    }
    if actions.is_empty() {
        println!("Everything is in sync.");
        return;
    }
    for action in actions {
        match action {
            Action::Create { name, target } => println!("create  {name} -> {}", target.display()),
            Action::Update { name, target } => println!("update  {name} -> {}", target.display()),
            Action::Remove { name } => println!("remove  {name}"),
            Action::Stale { name } => {
                println!("stale   {name} (run `zhop sync --prune` to remove it)")
            }
            Action::Conflict { name, reason } => println!("conflict {name}: {reason}"),
        }
    }
}
