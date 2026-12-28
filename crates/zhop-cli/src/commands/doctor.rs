use std::env;

use zhop_core::doctor::{self, Finding, Severity};
use zhop_core::error::{HopError, Result};
use zhop_core::resolve::home_dir;
use zhop_core::store::StoreFile;
use zhop_core::sync::resolve_sync_dir;

use crate::shell::Shell;

/// Set to `1` by the shell wrapper when it calls the binary.
const WRAPPER_ENV: &str = "ZHOP_SHELL_WRAPPER";

pub fn run(store: &StoreFile) -> Result<()> {
    let mut findings = store_findings(store)?;
    if env::var_os(WRAPPER_ENV).is_none() {
        findings.push(wrapper_warning());
    }

    if findings.is_empty() {
        println!("No problems found.");
        return Ok(());
    }

    for finding in &findings {
        let tag = match finding.severity {
            Severity::Error => "error  ",
            Severity::Warning => "warning",
        };
        println!("{tag}  {}: {}", finding.subject, finding.message);
    }

    let errors = findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .count();
    let warnings = findings.len() - errors;
    println!("\n{errors} error(s), {warnings} warning(s).");

    if errors > 0 {
        return Err(HopError::ProblemsFound(errors));
    }
    Ok(())
}

fn store_findings(store: &StoreFile) -> Result<Vec<Finding>> {
    let data = match store.load() {
        Ok(data) => data,
        // Report a broken store instead of just failing.
        Err(err @ (HopError::Json(_) | HopError::UnsupportedVersion { .. })) => {
            return Ok(vec![Finding::error("store", err.to_string())]);
        }
        Err(err) => return Err(err),
    };

    let home = home_dir()?;
    let (sync_dir, sync_error) = match resolve_sync_dir(&data.sync_dir, &home) {
        Ok(dir) => (Some(dir), None),
        Err(err) => (None, Some(err)),
    };

    let mut findings = doctor::check(&data, sync_dir.as_deref())?;
    if let Some(err) = sync_error {
        findings.push(Finding::error("sync_dir", err.to_string()));
    }
    Ok(findings)
}

fn wrapper_warning() -> Finding {
    let hint = match Shell::detect(env::var("SHELL").ok().as_deref()) {
        Some(Shell::Zsh) => r#"`eval "$(zhop init zsh)"` to ~/.zshrc"#,
        Some(Shell::Bash) => r#"`eval "$(zhop init bash)"` to ~/.bash_profile"#,
        None => r#"`eval "$(zhop init <shell>)"` to your shell config"#,
    };
    Finding::warning(
        "shell",
        format!(
            "the zhop shell wrapper is not active in this shell, so `zhop <name>` cannot change \
             directory. Add {hint}, then open a new terminal."
        ),
    )
}
