# herdr-core — hurt fork

A fork of [herdrdev/herdr-core](https://github.com/herdrdev/herdr-core), rebasing onto upstream
tags as releases land; `hurt` currently sits on `v0.1.23`.

Branches:

- `hurt` (default) is upstream plus our changes. This is the one you want.
- `master` holds only upstream's commits, kept by the older master-based flow; it is not
  always current — compare it with upstream before relying on it.
- `hurt-pre-<tag>-<date>` holds the `hurt` history from before a rebase onto a newer tag, so
  the previous base stays addressable somewhere besides one machine.

## What's different from upstream

- `server.status` lists the cores that dialed in (`api.rs`, `api/types.rs`, `tests/remote.rs`,
  `schema/hc.openrpc.json`);
- `scripts/restart-core.sh` runs an optional `~/.config/herdr-core/after-restart` program once
  the restart has gone through (`tests/restart_script.rs`);
- `INSTALL_FORK.md` (this file) and its README entry.

## Build and install (macOS)

```sh
git checkout hurt
just install
hc --version
```

`just install` builds the `Herdr Core.app` bundle and links `hc` and `herdr-core` into
`~/.local/bin`. A running server keeps the build it was started with until it is restarted.
macOS can ask to confirm system prompts again for each new build; signing the placed
`Herdr Core.app` with the same Developer ID every time avoids that. A check that says so at
once can live in the `after-restart` hook (see README).

## Following upstream

Adopt a release by its tag, not by the moving `master`:

```sh
git fetch upstream --tags
git branch hurt-pre-v<new>-$(date +%y%m%d) hurt
git push origin hurt-pre-v<new>-$(date +%y%m%d)
git rebase --onto v<new> "$(git merge-base hurt v<new>)" hurt
git push --force-with-lease origin hurt
```

Rebase from the merge-base of `hurt` and the new tag, not from the previous tag: between
`v0.1.22` and `v0.1.23` our `hurt` had also picked up upstream commits, and rebasing with the
previous tag as the base re-applied those as duplicates and conflicted (0.1.22 → v0.1.23
move, 02.12.2026). `git cherry -v v<new> hurt` afterwards must list only our commits.
Then build and install as above.
