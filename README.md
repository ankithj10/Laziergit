<div align="center">

<img src="src-tauri/icons/128x128.png" width="96" height="96" alt="LazierGit icon">

# LazierGit

**A lazygit-inspired desktop Git client, built with Rust, Tauri and Svelte.**

The speed and keyboard flow of [lazygit](https://github.com/jesseduffield/lazygit), with a real window, a commit graph and a mouse when you want one.

[![CI](https://github.com/ankithj10/Laziergit/actions/workflows/ci.yml/badge.svg)](https://github.com/ankithj10/Laziergit/actions/workflows/ci.yml)
![Platform](https://img.shields.io/badge/platform-Windows%2011-0078D4)
![Rust](https://img.shields.io/badge/Rust-stable-CE422B?logo=rust&logoColor=white)
![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)
![Svelte](https://img.shields.io/badge/Svelte-5-FF3E00?logo=svelte&logoColor=white)
<br>

<img src=".github/assets/overview.png" alt="LazierGit showing the branch list, working tree, commit graph and diff side by side">

</div>

## Overview

LazierGit is a desktop Git client for Windows, modeled on the terminal app [lazygit](https://github.com/jesseduffield/lazygit). It covers everyday work such as staging, committing, branching and syncing, as well as history tasks such as interactive rebase, conflict resolution, blame and bisect.

The main window shows branches, the working tree, the commit graph and the diff side by side, and the panels can be moved and resized. It can be used with the mouse or the keyboard: each panel has single-key shortcuts that can be remapped, and `Ctrl+K` opens a command palette.

Git operations run through the `git` installed on your machine, and a command log shows what was run and how long it took. Risky actions ask for confirmation, history rewrites leave a backup ref, and undo and redo work from the reflog.

The app is a single portable `.exe` with no installer. It is built with [Tauri](https://tauri.app/), with a Rust back end and a Svelte front end.

## Screenshots

### Interactive rebase

Pick, reword, edit, squash, fixup, drop and reorder commits, by mouse or keyboard. The old tip is saved under `refs/lazier-git/backup/`.

<img src=".github/assets/rebase.png" alt="Interactive rebase dialog with a fixup and a reword selected">

### Conflict resolution

Take ours, theirs or both for each conflict, or for the whole file, then apply and stage.

<img src=".github/assets/conflict.png" alt="Conflict resolver comparing both sides of a merge conflict">

### Commit actions

Right-click any commit to rebase, fix up, amend, reword, change its author and more.

<img src=".github/assets/menu.png" alt="Commit context menu beside the commit inspector">

### Themes

Follow the system, or pick Dark, Light, Carbon, Mulberry, Slate, Neutral Modern or Sage & Plum, then override individual colors.

<img src=".github/assets/light.png" alt="LazierGit in the light theme">

## Features

| Area | What you can do |
| --- | --- |
| **Staging** | Stage files, folders, hunks or single lines. Discard, ignore or stash a selection. |
| **Diffs** | Unified or split view, word-level highlighting, syntax highlighting, image comparison, external difftool. |
| **History** | Commit graph, search by message or path, blame, file history, compare any two refs, reflog. |
| **Rewriting** | Interactive rebase, fixup and autosquash, amend old commits, move or remove lines from a commit, cherry-pick, revert. |
| **Branches** | Create, rename, delete, merge, rebase (including `--onto`), upstream tracking, stacked branches, cleanup of local-only branches. |
| **More Git** | Stashes, tags, remotes, worktrees, submodules, bisect. |
| **Sync** | Fetch, pull, push and force-with-lease, optional background fetch, credential prompts. |
| **Hosting** | Pull request and branch links for GitHub, GitLab, Bitbucket, Azure DevOps and Gitea/Forgejo. Optional PR status through `gh` or `az`. |
| **Pull requests** | A list (`Ctrl+4`) of GitHub and Azure DevOps pull requests: filter by your part in them, check one out, open it in a worktree or in the browser. Turn it on in Settings; needs `gh` or `az`, signed in. It can also check for review requests in the background (off by default). |
| **Workflow** | Repository tabs, named environments that open several repos at once, custom commands, built-in command prompt. |

## Getting started

### Requirements

To run it:

- Windows 11 (it uses the built-in WebView2 runtime)
- [Git](https://git-scm.com/) on your `PATH`

To build it, you also need:

- [Rust](https://rustup.rs/) (stable)
- [Node.js](https://nodejs.org/) (LTS) and [pnpm](https://pnpm.io/) 10 or newer
- Visual Studio Build Tools with the **Desktop development with C++** workload

### Build a portable executable

```powershell
git clone https://github.com/ankithj10/Laziergit.git
cd Laziergit
pnpm install --frozen-lockfile
pnpm tauri build --no-bundle
```

The result is `src-tauri\target\release\lazier-git.exe`. Copy it to any folder you can write to and run it.

> [!NOTE]
> LazierGit writes its settings, window position and temporary files to a `data` folder beside the executable. Set `LAZIER_GIT_DATA_DIR` to put them somewhere else.

## Updating

Open **Settings > Updates** (or run **Check for updates** from the command palette). If a newer release is on GitHub, **Update** downloads it, checks it against the release's SHA-256 file, replaces the executable and restarts the app. The `data` folder is left as it is.

The app contacts GitHub only when you ask it to check.

## Keyboard shortcuts

Press `?` or `Ctrl+K` to search for any action. The most common defaults are below, and all of them can be changed in Settings (`Ctrl+,`).

| Anywhere | Key |
| --- | --- |
| Command palette | `Ctrl+K` / `?` |
| Pull requests | `Ctrl+4` |
| Open repository | `Ctrl+O` |
| Focus files / branches / commits | `2` / `3` / `4` |
| Pull / push | `p` / `P` |
| Fetch all remotes | `Ctrl+Shift+F` |
| Undo / redo | `z` / `Z` |
| Command log / command prompt | `Ctrl+J` / `` Ctrl+` `` |
| Next repository tab | `Ctrl+Tab` |

| Files panel | Key | Branches panel | Key | Commits panel | Key |
| --- | --- | --- | --- | --- | --- |
| Stage / unstage | `Space` | Check out | `Space` | Interactive rebase | `i` |
| Stage all | `a` | New branch | `n` | Squash / fixup | `s` / `f` |
| Commit | `c` | Merge into current | `M` | Reword | `r` |
| Amend last commit | `A` | Rebase onto | `r` | Drop | `d` |
| Discard | `d` | Rename | `R` | Copy / paste (cherry-pick) | `C` / `V` |
| Stash | `s` | Delete | `d` | Revert | `t` |

## Configuration

Settings can be changed in the app, or layered through TOML files, listed from lowest to highest priority:

1. `lazier-git.toml` in the app's config folder
2. `.lazier-git.toml` in any folder above a repository
3. `.git/lazier-git.toml` in the repository

The available keys are described in [docs/lazier-git.schema.json](docs/lazier-git.schema.json).

**Custom commands** come from your own `commands.json`, or from `.lazier-git/commands.json` in a repository. Commands shipped with a repository stay disabled until you review and trust them.

## Development

```powershell
.\dev.ps1          # menu: build, run, or hot reload
pnpm tauri dev     # run with hot reload (from a Developer PowerShell)
```

To work on the UI without the Rust backend, run `pnpm dev` and open <http://localhost:1420/?mock>.

Checks run by CI:

```powershell
pnpm check                                             # type and Svelte checks
pnpm test                                              # front-end tests
cd src-tauri
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
```

### Project layout

```text
src/                    Svelte 5 front end
src-tauri/src/          Tauri shell: commands, file watcher, portable mode
src-tauri/crates/
  gt-core/              Shared types
  gt-git/               Git operations (runs the git CLI)
  gt-testkit/           Test helpers
```

## Acknowledgements

Inspired by Jesse Duffield's [lazygit](https://github.com/jesseduffield/lazygit). LazierGit is an independent project and is not affiliated with it.
