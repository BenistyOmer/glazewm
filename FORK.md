# Our GlazeWM fork

Private fork of GlazeWM, based on [florensm/glazewm](https://github.com/florensm/glazewm)
(animations, stacks, overview, scrolling/dwindle layouts, special workspace), itself a fork of
[glzr-io/glazewm](https://github.com/glzr-io/glazewm).

## Remotes

| Remote | Repo | Use |
| --- | --- | --- |
| `origin` | BenistyOmer/glazewm (private) | Ours. `main` is what runs on void. |
| `florensm` | florensm/glazewm | Base fork. Merge his `main` as we see fit. |
| `upstream` | glzr-io/glazewm | Official. Cherry-pick fixes, pull PRs. |

Taking someone's PR (from any GitHub repo):

```sh
git fetch upstream pull/1406/head:pr/1406      # a PR on glzr-io/glazewm
git checkout -b feat/columns main && git merge pr/1406
```

## Deploying to void

`deploy/deploy.ps1` (run in an elevated PowerShell, it self-elevates otherwise):

```powershell
deploy\deploy.ps1                 # pull origin/main, build, install, restart
deploy\deploy.ps1 -Ref feat/x     # try a branch
deploy\deploy.ps1 -Local          # build the working tree as it is
deploy\deploy.ps1 -Rollback       # previous build back
deploy\deploy.ps1 -Status
```

It installs to `C:\Program Files\glzr.io\GlazeWM` (`cli\glazewm.exe` on PATH), keeps the
previous build in `GlazeWM.prev`, and points both the `GlazeWM-Elevated` logon task and the
Start menu entry at it. If the new build doesn't answer over IPC within 25s, or dies right
after starting, the previous build is put back. A failed `cargo build` installs nothing.

Config lives in `%USERPROFILE%\.glzr\glazewm\` (split files, `config.yaml` includes the rest).
It is not in this repo; deploying never touches it.

## Workflow

1. Branch off `main` (`feat/<name>`), develop, commit, push.
2. `deploy.ps1 -Ref feat/<name>` on void and use it for a while.
3. Happy: merge into `main`, push, `deploy.ps1`. Not happy: `deploy.ps1` (back to `main`).

`main` should always be what is deployed, so a reboot or a fresh deploy never surprises.
