use std::fs;
use std::path::PathBuf;

use assert_cmd::Command;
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

fn std_cmd(env: &Env) -> std::process::Command {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_zhop"));
    cmd.env("HOME", &env.home)
        .env("XDG_CONFIG_HOME", &env.xdg)
        .current_dir(&env.work);
    cmd
}

fn zhop(env: &Env) -> Command {
    Command::from_std(std_cmd(env))
}

fn canon(env: &Env, rel: &str) -> String {
    fs::canonicalize(env.work.join(rel))
        .unwrap()
        .display()
        .to_string()
}

#[test]
fn add_then_path_prints_canonical_path() {
    let env = setup();
    zhop(&env).args(["add", "proj", "proj"]).assert().success();
    zhop(&env)
        .args(["path", "proj"])
        .assert()
        .success()
        .stdout(format!("{}\n", canon(&env, "proj")));
}

#[test]
fn add_defaults_to_current_directory() {
    let env = setup();
    zhop(&env)
        .current_dir(env.work.join("proj"))
        .args(["add", "here"])
        .assert()
        .success();
    zhop(&env)
        .args(["path", "here"])
        .assert()
        .success()
        .stdout(format!("{}\n", canon(&env, "proj")));
}

#[test]
fn add_existing_requires_force() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env)
        .args(["add", "a", "proj"])
        .assert()
        .code(1)
        .stderr(predicate::str::contains("already exists"));

    fs::create_dir(env.work.join("other")).unwrap();
    zhop(&env)
        .args(["add", "a", "other", "--force"])
        .assert()
        .success();
    zhop(&env)
        .args(["path", "a"])
        .assert()
        .success()
        .stdout(format!("{}\n", canon(&env, "other")));
}

#[test]
fn invalid_and_reserved_names_are_usage_errors() {
    let env = setup();
    zhop(&env)
        .args(["add", "Foo"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("lowercase"));
    zhop(&env)
        .args(["add", "list"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("reserved"));
}

#[test]
fn add_missing_directory_exits_4() {
    let env = setup();
    zhop(&env)
        .args(["add", "x", "nope"])
        .assert()
        .code(4)
        .stderr(predicate::str::contains("not a directory"));
}

#[test]
fn path_unknown_exits_3() {
    let env = setup();
    zhop(&env)
        .args(["path", "nothing"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("not found"));
}

#[test]
fn prefix_resolves_and_ambiguous_exits_5() {
    let env = setup();
    for name in ["term2026-a", "term2026-b", "solo-x"] {
        zhop(&env).args(["add", name, "proj"]).assert().success();
    }

    zhop(&env).args(["path", "solo"]).assert().success();
    zhop(&env)
        .args(["path", "term2026"])
        .assert()
        .code(5)
        .stderr(predicate::str::contains("term2026-a").and(predicate::str::contains("term2026-b")));
}

#[test]
fn missing_target_exits_4_with_hint() {
    let env = setup();
    zhop(&env).args(["add", "proj", "proj"]).assert().success();
    fs::remove_dir(env.work.join("proj")).unwrap();

    zhop(&env)
        .args(["path", "proj"])
        .assert()
        .code(4)
        .stdout(predicate::str::is_empty())
        .stderr(
            predicate::str::contains("missing directory").and(predicate::str::contains("hint:")),
        );
}

#[test]
fn go_behaves_like_path() {
    let env = setup();
    zhop(&env).args(["add", "proj", "proj"]).assert().success();
    zhop(&env)
        .args(["go", "proj"])
        .assert()
        .success()
        .stdout(format!("{}\n", canon(&env, "proj")));
}

#[test]
fn rm_removes_bookmark_but_not_directory() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env)
        .args(["add", "term2026-a", "proj"])
        .assert()
        .success();

    zhop(&env).args(["rm", "a"]).assert().success();
    zhop(&env).args(["path", "a"]).assert().code(3);
    assert!(env.work.join("proj").is_dir());

    // rm needs the exact name: a prefix must never delete anything.
    zhop(&env).args(["rm", "term2026"]).assert().code(3);
    zhop(&env).args(["path", "term2026-a"]).assert().success();
    zhop(&env).args(["rm", "missing"]).assert().code(3);
}

#[test]
fn list_prints_sorted_names_and_paths() {
    let env = setup();
    zhop(&env).args(["add", "b", "proj"]).assert().success();
    zhop(&env).args(["add", "a", "proj"]).assert().success();

    zhop(&env)
        .args(["list", "--names"])
        .assert()
        .success()
        .stdout("a\nb\n");
    zhop(&env)
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains(canon(&env, "proj")));
}

#[test]
fn concurrent_processes_lose_nothing() {
    let env = setup();
    let children: Vec<_> = (0..8)
        .map(|i| {
            let mut cmd = std_cmd(&env);
            cmd.args(["add", &format!("p{i}"), "proj"]);
            cmd.spawn().unwrap()
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }

    zhop(&env)
        .args(["list", "--names"])
        .assert()
        .success()
        .stdout("p0\np1\np2\np3\np4\np5\np6\np7\n");
}

#[test]
fn version_flag_works() {
    let env = setup();
    zhop(&env)
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::starts_with("zhop "));
}

#[test]
fn tag_adds_sorted_deduplicated_tags() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env)
        .args(["tag", "a", "beta", "alpha", "beta"])
        .assert()
        .success()
        .stdout("Tags for 'a': alpha, beta\n");
    zhop(&env)
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("#alpha #beta"));
}

#[test]
fn untag_removes_tags() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env)
        .args(["tag", "a", "alpha", "beta"])
        .assert()
        .success();
    zhop(&env)
        .args(["untag", "a", "alpha", "missing"])
        .assert()
        .success()
        .stdout("Tags for 'a': beta\n");
    zhop(&env)
        .args(["untag", "a", "beta"])
        .assert()
        .success()
        .stdout("Tags for 'a': (none)\n");
}

#[test]
fn tag_validates_input_and_requires_exact_name() {
    let env = setup();
    zhop(&env)
        .args(["add", "term2026-a", "proj"])
        .assert()
        .success();

    // A prefix is not enough for mutating commands.
    zhop(&env).args(["tag", "term2026", "x"]).assert().code(3);
    zhop(&env)
        .args(["tag", "term2026-a", "Beta"])
        .assert()
        .code(2)
        .stderr(predicate::str::contains("lowercase"));
    // No tags given.
    zhop(&env).args(["tag", "term2026-a"]).assert().code(2);
}

#[test]
fn archive_hides_bookmark_but_exact_name_still_jumps() {
    let env = setup();
    zhop(&env).args(["add", "keep", "proj"]).assert().success();
    zhop(&env)
        .args(["add", "old-proj", "proj"])
        .assert()
        .success();
    zhop(&env)
        .args(["archive", "old-proj"])
        .assert()
        .success()
        .stdout("Archived 'old-proj'\n");

    zhop(&env)
        .args(["list", "--names"])
        .assert()
        .success()
        .stdout("keep\n");
    zhop(&env)
        .args(["list", "--all", "--names"])
        .assert()
        .success()
        .stdout("keep\nold-proj\n");
    zhop(&env)
        .args(["list", "--all"])
        .assert()
        .success()
        .stdout(predicate::str::contains("[archived]"));

    zhop(&env).args(["path", "old-proj"]).assert().success();
    zhop(&env).args(["path", "old"]).assert().code(3);

    zhop(&env)
        .args(["unarchive", "old-proj"])
        .assert()
        .success();
    zhop(&env)
        .args(["list", "--names"])
        .assert()
        .success()
        .stdout("keep\nold-proj\n");
}

#[test]
fn archive_requires_exact_name() {
    let env = setup();
    zhop(&env).args(["add", "keep", "proj"]).assert().success();
    zhop(&env).args(["archive", "ke"]).assert().code(3);
    zhop(&env).args(["archive", "nothing"]).assert().code(3);
    zhop(&env).args(["unarchive", "nothing"]).assert().code(3);
}

#[test]
fn list_filters_by_tag() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).args(["add", "b", "proj"]).assert().success();
    zhop(&env).args(["tag", "a", "work"]).assert().success();
    zhop(&env).args(["tag", "b", "home"]).assert().success();

    zhop(&env)
        .args(["list", "--names", "--tag", "work"])
        .assert()
        .success()
        .stdout("a\n");
    zhop(&env)
        .args(["list", "--names", "--tag", "nope"])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
}

#[test]
fn list_json_is_valid_and_complete() {
    let env = setup();
    zhop(&env)
        .args(["list", "--json"])
        .assert()
        .success()
        .stdout("[]\n");

    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).args(["tag", "a", "work"]).assert().success();
    let out = zhop(&env)
        .args(["list", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let value: serde_json::Value = serde_json::from_slice(&out).unwrap();

    assert_eq!(value.as_array().unwrap().len(), 1);
    let item = &value[0];
    assert_eq!(item["name"], "a");
    assert_eq!(item["path"], canon(&env, "proj"));
    assert_eq!(item["tags"][0], "work");
    assert_eq!(item["archived"], false);
    assert!(item["last_used_at"].is_null());
    assert!(item["created_at"].as_str().unwrap().ends_with('Z'));

    zhop(&env)
        .args(["list", "--json", "--names"])
        .assert()
        .code(2);
}

fn hub(env: &Env) -> PathBuf {
    env.home.join("zhop")
}

#[test]
fn sync_creates_symlinks_in_hub() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();

    zhop(&env)
        .arg("sync")
        .assert()
        .success()
        .stdout(predicate::str::contains("create  a"));
    let target = fs::read_link(hub(&env).join("a")).unwrap();
    assert_eq!(target.display().to_string(), canon(&env, "proj"));

    zhop(&env)
        .arg("sync")
        .assert()
        .success()
        .stdout("Everything is in sync.\n");
}

#[test]
fn sync_dry_run_changes_nothing() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();

    zhop(&env)
        .args(["sync", "--dry-run"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Dry run").and(predicate::str::contains("create  a")));
    assert!(!hub(&env).exists());
}

#[test]
fn sync_conflict_exits_4_and_keeps_real_directory() {
    let env = setup();
    fs::create_dir_all(hub(&env).join("a")).unwrap(); // a real directory
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).args(["add", "b", "proj"]).assert().success();

    zhop(&env)
        .arg("sync")
        .assert()
        .code(4)
        .stdout(predicate::str::contains("conflict a"));

    // The real directory is untouched; the other bookmark still synced.
    assert!(fs::symlink_metadata(hub(&env).join("a"))
        .unwrap()
        .file_type()
        .is_dir());
    assert!(fs::read_link(hub(&env).join("b")).is_ok());
}

#[test]
fn rm_and_archive_remove_only_managed_links() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).args(["add", "b", "proj"]).assert().success();
    zhop(&env).arg("sync").assert().success();
    std::os::unix::fs::symlink(env.work.join("proj"), hub(&env).join("hand")).unwrap();

    zhop(&env).args(["rm", "a"]).assert().success();
    assert!(fs::symlink_metadata(hub(&env).join("a")).is_err());

    zhop(&env).args(["archive", "b"]).assert().success();
    assert!(fs::symlink_metadata(hub(&env).join("b")).is_err());

    // The user's own link survives, and nothing is left to sync.
    assert!(fs::symlink_metadata(hub(&env).join("hand")).is_ok());
    zhop(&env)
        .arg("sync")
        .assert()
        .success()
        .stdout("Everything is in sync.\n");
}

#[test]
fn sync_prune_removes_stale_links_only_when_asked() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).arg("sync").assert().success();

    // Remove the bookmark behind zhop's back (as a hand edit or the GUI might).
    let store_path = env.xdg.join("zhop/bookmarks.json");
    let mut value: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&store_path).unwrap()).unwrap();
    value["bookmarks"].as_object_mut().unwrap().remove("a");
    fs::write(&store_path, serde_json::to_string_pretty(&value).unwrap()).unwrap();

    zhop(&env)
        .arg("sync")
        .assert()
        .success()
        .stdout(predicate::str::contains("stale   a"));
    assert!(fs::symlink_metadata(hub(&env).join("a")).is_ok());

    zhop(&env)
        .args(["sync", "--prune"])
        .assert()
        .success()
        .stdout(predicate::str::contains("remove  a"));
    assert!(fs::symlink_metadata(hub(&env).join("a")).is_err());
}

/// `zhop doctor` with the wrapper marker set, so the wrapper warning stays out of the way.
fn doctor(env: &Env) -> Command {
    let mut cmd = zhop(env);
    cmd.env("ZHOP_SHELL_WRAPPER", "1").arg("doctor");
    cmd
}

#[test]
fn doctor_healthy_store_passes() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    doctor(&env)
        .assert()
        .success()
        .stdout("No problems found.\n");
}

#[test]
fn doctor_warns_when_wrapper_is_missing_but_still_succeeds() {
    let env = setup();
    zhop(&env)
        .env_remove("ZHOP_SHELL_WRAPPER")
        .arg("doctor")
        .assert()
        .success()
        .stdout(
            predicate::str::contains("wrapper is not active")
                .and(predicate::str::contains("0 error(s), 1 warning(s)")),
        );
}

#[test]
fn doctor_errors_exit_1() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    fs::remove_dir(env.work.join("proj")).unwrap();

    doctor(&env)
        .assert()
        .code(1)
        .stdout(
            predicate::str::contains("error")
                .and(predicate::str::contains("target directory is missing")),
        )
        .stderr(predicate::str::contains("problem(s) found"));
}

#[test]
fn doctor_warns_about_duplicate_paths() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).args(["add", "b", "proj"]).assert().success();

    doctor(&env)
        .assert()
        .success()
        .stdout(predicate::str::contains("a, b: all point to"));
}

#[test]
fn doctor_notices_bookmarks_missing_from_the_hub() {
    let env = setup();
    zhop(&env).args(["add", "a", "proj"]).assert().success();
    zhop(&env).arg("sync").assert().success();
    zhop(&env).args(["add", "b", "proj"]).assert().success();

    doctor(&env)
        .assert()
        .success()
        .stdout(predicate::str::contains("b: no symlink"));
}

#[test]
fn doctor_reports_a_corrupt_store() {
    let env = setup();
    fs::create_dir_all(env.xdg.join("zhop")).unwrap();
    fs::write(env.xdg.join("zhop/bookmarks.json"), "not json").unwrap();

    doctor(&env)
        .assert()
        .code(1)
        .stdout(predicate::str::contains("store:"));
}
