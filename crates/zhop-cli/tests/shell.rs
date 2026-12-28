use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use assert_cmd::Command as AssertCommand;
use predicates::prelude::*;
use tempfile::{tempdir, TempDir};

struct Env {
    _tmp: TempDir,
    home: PathBuf,
    xdg: PathBuf,
    work: PathBuf,
}

fn setup() -> Env {
    let tmp = tempdir().unwrap();
    let home = tmp.path().join("home");
    let xdg = tmp.path().join("xdg");
    let work = tmp.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&xdg).unwrap();
    fs::create_dir_all(work.join("proj")).unwrap();
    Env {
        _tmp: tmp,
        home,
        xdg,
        work,
    }
}

fn canon(path: &Path) -> String {
    fs::canonicalize(path).unwrap().display().to_string()
}

/// Shells to test against; missing ones are skipped.
/// `/bin/bash` is bash 3.2 on macOS, which is exactly what we must support.
fn shells() -> Vec<&'static str> {
    ["/bin/bash", "zsh"]
        .into_iter()
        .filter(|s| Command::new(*s).arg("--version").output().is_ok())
        .collect()
}

fn init_line(shell: &str) -> &'static str {
    if shell.ends_with("bash") {
        r#"eval "$(zhop init bash)""#
    } else {
        r#"eval "$(zhop init zsh)""#
    }
}

fn run_shell(shell: &str, env: &Env, script: &str) -> Output {
    let bin_dir = Path::new(env!("CARGO_BIN_EXE_zhop")).parent().unwrap();
    let path = format!(
        "{}:{}",
        bin_dir.display(),
        std::env::var("PATH").unwrap_or_default()
    );

    let mut cmd = Command::new(shell);
    if shell.ends_with("bash") {
        cmd.args(["--noprofile", "--norc", "-c"]);
    } else {
        cmd.args(["-f", "-c"]);
    }
    cmd.arg(script)
        .env("PATH", path)
        .env("HOME", &env.home)
        .env("XDG_CONFIG_HOME", &env.xdg)
        .current_dir(&env.work)
        .output()
        .unwrap()
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn hop_bin() -> AssertCommand {
    AssertCommand::new(env!("CARGO_BIN_EXE_zhop"))
}

#[test]
fn init_emits_wrapper_and_completion() {
    hop_bin().args(["init", "zsh"]).assert().success().stdout(
        predicate::str::contains("zhop() {").and(predicate::str::contains("compdef _zhop zhop")),
    );
    hop_bin().args(["init", "bash"]).assert().success().stdout(
        predicate::str::contains("zhop() {")
            .and(predicate::str::contains("complete -F _zhop_complete zhop")),
    );
}

#[test]
fn init_detects_shell_from_env() {
    hop_bin()
        .arg("init")
        .env("SHELL", "/bin/zsh")
        .assert()
        .success()
        .stdout(predicate::str::contains("compdef _zhop zhop"));
    hop_bin()
        .arg("init")
        .env("SHELL", "/usr/bin/fish")
        .assert()
        .code(2);
}

#[test]
fn init_rejects_fish() {
    hop_bin().args(["init", "fish"]).assert().code(2);
}

#[test]
fn wrapper_jumps_with_plain_and_go_forms() {
    for shell in shells() {
        let env = setup();
        let script = format!(
            "{}\nzhop add proj proj >/dev/null\nzhop proj\npwd -P\ncd ..\nzhop go proj\npwd -P\n",
            init_line(shell)
        );
        let out = run_shell(shell, &env, &script);
        let proj = canon(&env.work.join("proj"));
        assert_eq!(stdout(&out), format!("{proj}\n{proj}\n"), "shell: {shell}");
    }
}

#[test]
fn wrapper_passes_flags_through_without_cd() {
    for shell in shells() {
        let env = setup();
        let script = format!("{}\nzhop --version\npwd -P\n", init_line(shell));
        let out = run_shell(shell, &env, &script);
        let text = stdout(&out);
        let lines: Vec<&str> = text.lines().collect();

        assert_eq!(lines.len(), 2, "shell: {shell}, output: {text}");
        assert!(lines[0].starts_with("zhop "), "shell: {shell}");
        assert_eq!(lines[1], canon(&env.work), "shell: {shell}");
    }
}

#[test]
fn wrapper_failed_lookup_does_not_cd() {
    for shell in shells() {
        let env = setup();
        let script = format!(
            "{}\nzhop nothing 2>/dev/null\necho \"rc=$?\"\npwd -P\n",
            init_line(shell)
        );
        let out = run_shell(shell, &env, &script);
        assert_eq!(
            stdout(&out),
            format!("rc=3\n{}\n", canon(&env.work)),
            "shell: {shell}"
        );
    }
}

#[test]
fn bash_completion_suggests_bookmark_names() {
    if !shells().contains(&"/bin/bash") {
        return;
    }
    let env = setup();
    let script = r#"eval "$(zhop init bash)"
zhop add proj proj >/dev/null
zhop add other proj >/dev/null
COMP_WORDS=(zhop pr)
COMP_CWORD=1
_zhop_complete
echo "${COMPREPLY[*]}"
"#;
    let out = run_shell("/bin/bash", &env, script);
    assert_eq!(stdout(&out), "proj\n");
}

#[test]
fn wrapper_tells_doctor_it_is_installed() {
    for shell in shells() {
        let env = setup();
        let script = format!(
            "{}\nzhop doctor\necho ---\ncommand zhop doctor\n",
            init_line(shell)
        );
        let out = run_shell(shell, &env, &script);
        let text = stdout(&out);
        let (through_wrapper, direct) = text.split_once("---\n").unwrap();

        assert_eq!(through_wrapper, "No problems found.\n", "shell: {shell}");
        assert!(
            direct.contains("wrapper is not active"),
            "shell: {shell}, output: {text}"
        );
    }
}
