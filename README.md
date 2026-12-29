# zhop

[![CI](https://github.com/DavidAsrorxonov/zhop/actions/workflows/ci.yml/badge.svg)](https://github.com/DavidAsrorxonov/zhop/actions/workflows/ci.yml)

**Named directory bookmarks for your shell.** Pin a folder once, then jump to it from anywhere by name.

```console
$ cd ~/Desktop/Workspace/Projects/Unit/Integrate/Term2026/test
$ zhop add term2026-test .
Added 'term2026-test' -> /Users/alice/Desktop/Workspace/Projects/Unit/Integrate/Term2026/test

$ cd /
$ zhop term2026-test          # or any unique prefix: zhop term2026-t
$ pwd
/Users/alice/Desktop/Workspace/Projects/Unit/Integrate/Term2026/test
```

## Why

Deeply nested project paths are slow to type, and history-based jumpers can mix up similarly named folders (`Term2025/test` vs `Term2026/test`). With zhop you choose the name, so the jump is always exactly where you meant.

## Features

- **Jump by name or unique prefix** with `zhop <name>`, in **zsh** and **bash** (including the bash 3.2 that ships with macOS), with tab completion.
- **Tags and archiving** to keep long bookmark lists tidy.
- **Symlink hub** (`~/zhop/<name>`): the same bookmarks as real symlinks, so `cd ~/zhop/<name>` works in editors, scripts and shells without the wrapper.
- **`zhop doctor`** finds missing folders, duplicates, sync conflicts and setup problems.
- **Safe by design:** locked, atomic writes (two terminals can't corrupt your bookmarks), one rolling backup, and it never deletes a directory or overwrites a real file.
- **Scriptable:** `zhop path <name>` prints only the path, `zhop list --json` prints JSON, and exit codes are documented.

## Install

You need a stable [Rust toolchain](https://rustup.rs). zhop is developed and tested on macOS.

```bash
git clone https://github.com/DavidAsrorxonov/zhop.git
cd zhop
cargo install --path crates/zhop-cli
zhop --version
```

Or straight from GitHub:

```bash
cargo install --git https://github.com/DavidAsrorxonov/zhop zhop-cli
```

Make sure `~/.cargo/bin` is on your `PATH`. Prebuilt binaries and a Homebrew formula are planned.

## Shell setup

A program cannot change its parent shell's directory, so zhop gives your shell a small function that does the `cd`. Add one line to your shell config, then open a new terminal tab:

| Shell | File                                                   | Line                       |
| :---- | :----------------------------------------------------- | :------------------------- |
| bash  | `~/.bash_profile` (macOS Terminal starts login shells) | `eval "$(zhop init bash)"` |
| zsh   | `~/.zshrc`, **after** the `compinit` line              | `eval "$(zhop init zsh)"`  |

Check it worked with `type zhop` (it should say "shell function") or `zhop doctor`.

## Quick start

```bash
cd ~/some/deep/project
zhop add myproj .             # bookmark the current directory
zhop list                     # see all bookmarks
cd ~
zhop myproj                   # jump
zhop tag myproj work school   # organize
zhop list --tag work
zhop archive myproj           # hide it from `list` (exact name still jumps)
```

## Commands

| Command                                                   | What it does                                                                                                                                        |
| :-------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------- |
| `zhop <name>`                                             | Jump to a bookmark (exact name, or a unique prefix)                                                                                                 |
| `zhop go <name>`                                          | Same, as an explicit form                                                                                                                           |
| `zhop add <name> [path]`                                  | Bookmark `path` (default: current directory). `--force` replaces an existing bookmark; `--keep-symlinks` stores the path without resolving symlinks |
| `zhop rm <name>`                                          | Remove a bookmark. Never deletes the directory. Needs the exact name                                                                                |
| `zhop list`                                               | Show bookmarks. `--all` includes archived, `--names` prints names only, `--tag <t>` filters, `--json` prints JSON                                   |
| `zhop path <name>`                                        | Print the bookmark's directory and nothing else                                                                                                     |
| `zhop tag <name> <tag>...` / `zhop untag <name> <tag>...` | Add or remove tags                                                                                                                                  |
| `zhop archive <name>` / `zhop unarchive <name>`           | Hide or restore a bookmark                                                                                                                          |
| `zhop sync`                                               | Update the symlink hub. `--dry-run` previews, `--prune` removes stale links                                                                         |
| `zhop doctor`                                             | Check bookmarks, symlinks and shell setup                                                                                                           |
| `zhop init [zsh\|bash]`                                   | Print the shell integration (wrapper and completion)                                                                                                |

### Names and matching

- Bookmark names are 1-64 characters: lowercase letters, digits, `.`, `_`, `-`, starting with a letter or digit.
- Command words (`add`, `rm`, `list`, `go`, ...) are reserved and can't be bookmark names, so a bookmark can never be shadowed by a command.
- Jumping tries the **exact name** first, then a **unique prefix**. If a prefix matches several bookmarks, zhop lists them and does nothing.
- Commands that change data (`rm`, `tag`, `untag`, `archive`, `unarchive`) always need the exact name, so a typo can't affect the wrong bookmark.
- Archived bookmarks are hidden from `list`, completion and prefix matching, but `zhop <exact-name>` still jumps to them.

### JSON output

```console
$ zhop list --json
[
  {
    "archived": false,
    "created_at": "2026-12-21T09:00:00Z",
    "last_used_at": null,
    "name": "term2026-test",
    "path": "/Users/alice/Desktop/Workspace/Projects/Unit/Integrate/Term2026/test",
    "tags": [
      "integrate",
      "term2026"
    ]
  }
]
```

## Symlink hub

`zhop sync` mirrors your active bookmarks as symlinks in `~/zhop/`:

```console
$ zhop sync
create  term2026-test -> /Users/alice/Desktop/Workspace/Projects/Unit/Integrate/Term2026/test
$ cd ~/zhop/term2026-test
```

- zhop records the links it creates in `~/zhop/.zhop-managed` and **only ever touches those**. Links you made yourself are left alone.
- A real file or directory in the way is reported as a **conflict** and is never overwritten. Other bookmarks still sync, and the command exits with code 4.
- Removing or archiving a bookmark removes its link. `zhop sync --prune` also cleans up links whose bookmark disappeared some other way.
- The hub location is the `sync_dir` setting in `bookmarks.json` (default `~/zhop`; it must be absolute or start with `~`).
- Not using it? Don't run `zhop sync`, and nothing is ever created.

## Diagnostics

```console
$ zhop doctor
warning  a, b: all point to /Users/alice/projects/shared
0 error(s), 1 warning(s).
```

It checks for invalid names, missing target folders, several bookmarks for one folder, symlink hub problems (conflicts, stale or broken links), a damaged `bookmarks.json`, and whether the shell wrapper is active. It exits 1 only when it finds errors; warnings alone exit 0.

## Where things live

| Path                                | Purpose                                                                 |
| :---------------------------------- | :---------------------------------------------------------------------- |
| `~/.config/zhop/bookmarks.json`     | Your bookmarks (readable, sorted JSON; safe to keep in a dotfiles repo) |
| `~/.config/zhop/bookmarks.json.bak` | The previous version, kept automatically                                |
| `~/.config/zhop/bookmarks.lock`     | Lock file that keeps concurrent runs safe                               |
| `~/zhop/`                           | Symlink hub (only if you run `zhop sync`)                               |

`$XDG_CONFIG_HOME` is respected: if set to an absolute path, the config lives in `$XDG_CONFIG_HOME/zhop`.

## Exit codes

| Code | Meaning                                                                                   |
| :--- | :---------------------------------------------------------------------------------------- |
| 0    | Success                                                                                   |
| 1    | General error (I/O, store busy or unreadable, name already exists, `doctor` found errors) |
| 2    | Usage error (including invalid names and tags)                                            |
| 3    | Bookmark not found                                                                        |
| 4    | Directory missing, or sync conflict                                                       |
| 5    | Ambiguous prefix                                                                          |

`zhop path <name>` prints to stdout only on success, so `cd "$(zhop path myproj)"` is safe in scripts.

## Status and limitations

zhop is **pre-1.0**. It works and is well tested (98 automated tests, including the shell wrapper inside real bash and zsh), but:

- The file format may still change before 1.0. Back up `bookmarks.json` if you rely on it.
- Developed and tested on **macOS**. Linux should work but is untested. Windows is not supported.
- bash and zsh only; fish is planned.
- `last_used_at` is part of the format but not recorded yet.
- No fuzzy matching: it is exact name or unique prefix on purpose.

See [ARCHITECTURE.md](ARCHITECTURE.md) for the design, the decision log and the roadmap.

## Uninstall

```bash
cargo uninstall zhop-cli
# remove the `eval "$(zhop init ...)"` line from your shell config
rm -r ~/.config/zhop    # your bookmarks
rm -r ~/zhop            # the hub (contains only symlinks), if you used `zhop sync`
```

## Development

```bash
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The workspace has two crates: `zhop-core` (all the logic: store, sync, diagnostics) and `zhop-cli` (the `zhop` binary). Every test runs against its own temporary `HOME`, so your real bookmarks are never touched.

## License

[MIT](LICENSE) © 2026 Asrorkhonov Dovudkhon
