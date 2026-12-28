# CrossMX Studio agent guide

Rust/GPUI desktop app for crossmx readers. See [README.md](README.md) for the
crates and how to build.

## Workflow

- `main` is the integration branch. Work happens on ticket branches named
  `GCA-<n>/<short-description>`, for example `GCA-7/workspace-and-ci`, created
  from an up-to-date `main`.
- Merge pull requests with merge commits. No squash, no rebase merges, no force
  push.
- Delete a branch once its pull request merges, on the remote and locally.
- CI (fmt, clippy, cargo deny, and tests and build on Windows and Linux) must
  pass before a merge.
- macOS runners are never used on pull requests or pushes
  (`scripts/check-runners.sh` enforces it). Test on your own Mac, and before a
  release or for a macOS-specific change start the hosted run by hand:
  `gh workflow run macos.yml --ref <branch>`.

## Agent rules

These follow the rules of the crossmx fork
([crossmx-reader](https://github.com/elvisgastelum/crossmx-reader)).

- Base claims on repository evidence and cite paths and line numbers.
- Before adding a crate, dependency, setting or public API, tie it to the ticket
  and check what already exists. Do not add scope the ticket does not ask for.
- Pin every dependency to an exact version in the root `Cargo.toml`; crates use
  `workspace = true`.
- Only `studio-design` and `studio-app` may depend on gpui or gpui-kit.
- Fully autonomous end-to-end agents are forbidden. The owner gives standing
  approval for agents to commit, push branches to `origin`, open pull requests
  and write their descriptions (what changed, why, how it was verified). Merging
  into `main` follows the owner's instructions.
- Review subagents only read code, diffs, history and recorded checks. They do
  not write files, run builds or tests, commit or push. The main agent owns
  verification.
- Hardware testing on readers stays with the owner and is required before a
  stable release.
- Run one build at a time on shared machines.
- Repository prose uses plain English. Code comments are short and still useful
  after the merge.

## No AI attribution

Commits, pull request titles, descriptions and comments carry no AI metadata:
no `Co-Authored-By` trailers for AI, no "Generated with" lines, no model names,
no session links and no AI badges.
