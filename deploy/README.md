# Single-machine Docker deployment

This directory contains the server-side assets used by `scripts/deploy.ps1`.
The deployment shape is fixed:

1. The developer machine builds the frontend and cross-compiles the static
   binary.
2. The binary is pushed to the server.
3. The server assembles a `FROM scratch` image from local files; it does not
   pull or compile the application.
4. The server swaps the binary atomically, recreates the container, and runs a
   health gate. If the gate fails, it rolls back to the previous binary.

## Prerequisites

| Location | Requirement |
|---|---|
| Developer machine | PowerShell 5.1+, Rust/cargo, zig 0.13.0, Node.js/npm, git, ssh/scp |
| Sibling checkouts | `hermes-core/` and `hermes-driver/` pinned to `.github/*-revision`; `cargo zigbuild` reads both path dependencies |
| Server | aarch64 Linux, Docker with the Compose plugin, passwordless SSH key access, user in the `docker` group |
| Developer `.env` | `DEPLOY_SSH_HOST`, `DEPLOY_SSH_USER`, `DEPLOY_SSH_PORT` |

The cross-compile target is `aarch64-unknown-linux-musl`; the binary is written
to `target/aarch64-unknown-linux-musl/release/hermes-router`.

## Files

| File | Purpose |
|---|---|
| `Dockerfile` | Server image: `FROM scratch` + static binary + host CA bundle. No `VOLUME` declaration; Compose owns the mounts. Missing host CA bundle fails closed. |
| `docker-compose.yml` | Production leg: container `hermes-router`, host port `2017`, memory limit, log rotation, `./db` and `./logs` bind mounts. |
| `remote/init-remote.sh` | First-time setup: directories, `.env` with JWT/channel secrets and trusted proxies, idempotent `docker` group membership. |
| `remote/apply-release.sh` | Production release: lock → executable check → rolling binary backup → hard-failing database snapshot → atomic swap → container recreate → `/ready` gate → automatic rollback. |
| `remote/apply-test.sh` | Test leg: independent lock, executable check, stop test container, database guard (default keep; `--refresh-db` replays from production), snapshot, rolling backup, swap, five `/ready` gates including the `staging` role. |
| `remote/docker-compose-test.yml` | Test leg: container `hermes-router-test`, host port `2018`, independent data directory, `HERMES_ROUTER_DEPLOYMENT_ROLE=staging`. |
| `remote/promote-prod.sh` | Historical two-leg gate. Current releases use `deploy.ps1 -Both`; this script is not the default entry point. |
| `remote/rollback-snapshot.sh` | Manual pre-deployment snapshot: binary (if present), SQLite database, `secret`/`jwt-secret`, `manifest.json`. Append-only. |
| `remote/restore-snapshot.sh` | Manual paired rollback: verify snapshot hashes → stop container → restore database/keys/binary → run the `apply-release.sh` health gate. |

`rollback-snapshot.sh` and `restore-snapshot.sh` are server-side manual assets;
`deploy.ps1` does not push them automatically. If `binary_present` is `false` in
a snapshot manifest, the binary was not included and must be supplied separately
for a rollback.

## Server layout

Production lives in `~/hermes-router/` (the test leg in
`~/hermes-router-test/`, same shape):

```text
hermes-router/
├── .env                    # 600; generated on first init, never overwritten by releases
├── docker-compose.yml      # copy of deploy/docker-compose.yml
├── apply-release.sh        # copy of deploy/remote/apply-release.sh
├── Dockerfile              # copy of deploy/Dockerfile
├── hermes-router           # current binary (atomically swapped from hermes-router.new)
├── deploy.lock             # flock mutex
├── backups                 # rolling binary backups (3 retained)
├── db                      # SQLite data directory (bind-mounted to /data)
└── logs                    # structured log directory (bind-mounted to /logs)
```

`db` and `logs` are relative to the compose file; `docker-compose.yml` uses
`./db:/data` and `./logs:/logs`.

## Usage

```powershell
# First deployment
powershell -File scripts/deploy.ps1 -Init

# Update production
powershell -File scripts/deploy.ps1

# Update the test leg only, or both legs
powershell -File scripts/deploy.ps1 -TestLeg
powershell -File scripts/deploy.ps1 -Both
```

Useful flags: `-SkipFrontend` reuses an existing `webui/dist`; `-SkipVerify`
skips the post-deploy verification pass; `-Migrate` runs the schema migration on
the target database.

The deploy script builds the frontend, cross-compiles the binary, uploads it,
runs the server-side apply script, and waits for `/ready`. A failed gate
restores the previous binary and leaves the database snapshot for inspection.

## Data and snapshots

- One gateway process per database. Do not run production and test containers
  against the same SQLite file.
- The snapshot root defaults to `$HOME/hermes-router-snapshots/{prod,test}` and
  can be overridden with `HERMES_ROUTER_SNAPSHOT_ROOT`.
- Snapshots include the database and the master/JWT keys. Treat them as secrets.
- `POST /api/v1/admin/backup` and `/restore` are the in-app equivalents.

## Manual rollback

1. Stop the container.
2. Restore the previous binary and the matching database/keys snapshot.
3. Start the container.
4. Wait for `/ready`.
5. Confirm the instance count and wallet integrity before reopening traffic.
