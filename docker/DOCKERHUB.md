# Dopbase: self-hosted secrets manager for developers and AI coding agents

[Dopbase](https://dopbase.com) is an open-source secrets manager that you host yourself. It keeps application secrets organized by project and environment, encrypts every value, and injects them into your app when it starts. Your repository no longer needs a `.env` file that a teammate, a CI job, or an AI coding agent such as Claude Code, Cursor, or Codex could read.

This is the official Dopbase Docker image. The server, the CLI, and the Admin UI ship in one `dopbase` executable and the data lives in SQLite, so there is no separate database or frontend to deploy.

- Website: [dopbase.com](https://dopbase.com)
- Documentation: [docs.dopbase.com](https://docs.dopbase.com)
- Source code: [github.com/dopbase/dopbase](https://github.com/dopbase/dopbase)
- License: Apache 2.0

## Supported tags

| Tag               | Dopbase version | Platforms                    |
| ----------------- | --------------- | ---------------------------- |
| `0.2.6`, `latest` | 0.2.6           | `linux/amd64`, `linux/arm64` |
| `0.2.5`           | 0.2.5           | `linux/amd64`, `linux/arm64` |
| `0.2.4`           | 0.2.4           | `linux/amd64`, `linux/arm64` |
| `0.2.3`           | 0.2.3           | `linux/amd64`, `linux/arm64` |
| `0.2.2`           | 0.2.2           | `linux/amd64`, `linux/arm64` |
| `0.2.1`           | 0.2.1           | `linux/amd64`, `linux/arm64` |
| `0.2.0`           | 0.2.0           | `linux/amd64`, `linux/arm64` |

Pin a version tag in production. `latest` moves to each new release, and a data volume from 0.1.x does not start on 0.2.x (see "Upgrading from 0.1.x" below). A volume that 0.2.1 has opened doesn't start on 0.2.0 again, and one that 0.2.2 has opened doesn't start on 0.2.1. Releases 0.2.3 to 0.2.6 don't migrate the database, so a volume can move between 0.2.2 and 0.2.6 either way.

## Quick start with Docker

```bash
docker run -d --name dopbase --init \
  --stop-timeout 15 \
  --cap-drop ALL \
  --security-opt no-new-privileges:true \
  -e DOPBASE_ROOT_EMAIL=root@dopbase.com \
  -e DOPBASE_PUBLIC_URL=http://localhost:8840 \
  -p 127.0.0.1:8840:8840 \
  -v dopbase-data:/data \
  dopbase/dopbase:0.2.6
```

On a new volume, Dopbase creates the root account for that email and prints a generated password once. Read it from the startup output:

```bash
docker logs dopbase
```

Open http://localhost:8840 and sign in. Docker keeps the startup output in the container log, so treat that log as sensitive. Later starts keep the existing account and ignore `DOPBASE_ROOT_EMAIL`.

If you leave out `DOPBASE_ROOT_EMAIL`, the startup output has a one-time setup link instead. Open it to create the root account in the browser or to restore a backup.

## Run Dopbase with Docker Compose

```yaml
services:
  dopbase:
    image: dopbase/dopbase:0.2.6
    environment:
      DOPBASE_ROOT_EMAIL: root@dopbase.com
      DOPBASE_PUBLIC_URL: http://localhost:8840
    ports:
      - "127.0.0.1:8840:8840"
    volumes:
      - dopbase-data:/data
    healthcheck:
      test:
        [
          "CMD",
          "wget",
          "--quiet",
          "--output-document=/dev/null",
          "http://127.0.0.1:8840/api/v1/health",
        ]
      interval: 60s
      timeout: 3s
      start_period: 10s
      retries: 6
    init: true
    restart: unless-stopped
    stop_grace_period: 15s
    cap_drop:
      - ALL
    security_opt:
      - no-new-privileges:true

volumes:
  dopbase-data:
```

```bash
docker compose up -d
docker compose logs dopbase
```

Behind an HTTPS reverse proxy, set `DOPBASE_PUBLIC_URL` to the address people use, such as `https://example.dopbase.dev`, and forward requests to port 8840 of the container.

## Configuration

Set these environment variables on the container.

| Variable                       | Default          | What it does                                                                        |
| ------------------------------ | ---------------- | ----------------------------------------------------------------------------------- |
| `DOPBASE_ROOT_EMAIL`           | none             | Email for the root account on the first start. Ignored once the instance is set up. |
| `DOPBASE_PUBLIC_URL`           | detected address | URL shown to clients and used in generated links.                                   |
| `DOPBASE_HOST`                 | `0.0.0.0`        | Network interface the server binds to.                                              |
| `DOPBASE_PORT`                 | `8840`           | Port the server listens on.                                                         |
| `DOPBASE_DATA_DIR`             | `/data`          | Directory for the database, configuration, and master key.                          |
| `DOPBASE_WEB_UI`               | `true`           | Turns the Admin UI on or off.                                                       |
| `DOPBASE_RBAC`                 | `false`          | Turns on adding and editing people, groups, and their access.                       |
| `DOPBASE_RBAC_MAX_USERS`       | no limit         | Most active people the instance holds while `DOPBASE_RBAC=true`.                    |
| `DOPBASE_SSO`                  | `false`          | Turns on single sign-on.                                                            |
| `DOPBASE_AUDIT_RETENTION_DAYS` | `365`            | Days to keep audit records. `0` keeps them forever.                                 |
| `DOPBASE_ERROR_REPORTING`      | `true`           | Sends errors, traces and logs to Dopbase's Sentry. `false` turns it off.            |

The [environment variable reference](https://docs.dopbase.com/cli/environment-variables) lists the rest, and the [self-hosting guide](https://docs.dopbase.com/self-hosting/) covers day-to-day operations.

## Data and backups

The container runs as the `dopbase` user (UID 10001) and keeps the SQLite database, the configuration, and the master key in `/data`. Mount a volume there. If you bind-mount a host directory, UID 10001 needs write access to it, because the container does not change ownership at startup.

Anyone who has the volume has both the database and the master key, so protect it like the secrets themselves. Run one server per data volume.

Dopbase creates encrypted backups of an instance. The [backups and restore guide](https://docs.dopbase.com/guide/backups-and-restore) has the steps.

## Use the secrets in your app

Install the Dopbase CLI on the machine that runs your app, connect it to your server, and start the app through `dopbase run`:

```bash
curl -fsSL https://dopbase.com/install.sh | sh
dopbase connect https://example.dopbase.dev
dopbase login
dopbase init myapp/dev --from .env
dopbase run myapp/dev -- node server.js
```

On Windows, install the CLI in PowerShell with `irm https://dopbase.com/install.ps1 | iex` instead of the `curl` line.

`dopbase run` passes one environment's secrets to the process as environment variables and writes no `.env` file. The [quick-start guide](https://docs.dopbase.com/guide/quick-start) walks through signing in, importing a `.env` file, and running an app.

AI agents get their own accounts and tokens. A token can be limited to secret names, which lets an agent see which variables exist while the server refuses to give it the values. See [AI agent access](https://docs.dopbase.com/guide/ai-agent-access).

## How secrets are protected

Each secret value is encrypted with XChaCha20-Poly1305 under its own random 256-bit data key, and that key is wrapped with the master key. The master key is a file outside the database, so a copy of the database alone reveals no values.

Application logs and audit events record what happened and never the values. The audit log is a hash chain that `dopbase audit verify` checks.

Read [how Dopbase works](https://dopbase.com/how-it-works) and the [security documentation](https://docs.dopbase.com/security/) for the details.

## New in Dopbase 0.2.6

Version 0.2.6 changes some of the CLI's JSON output, so check scripts that call it through `docker exec`. With `--json`, errors use the server's own code, such as `PROJECT_NOT_FOUND`, instead of `CLI_ERROR`. `dopbase --json backup --output FILE` returns `local_path` instead of `localPath`, and `dopbase --json secret delete` prints the deleted key instead of `null`. `dopbase export` and `dopbase audit export` refuse `--force` without `--output`.

In the Admin UI, the `.env` editor grows with its text and can generate a password, token or key. The first visit downloads less than half as much, because the server compresses the UI's files. On your own machine, `npm install --global dopbase` installs the CLI, and `dopbase init` links a folder to a project that already exists. 0.2.6 doesn't migrate the database.

Version 0.2.5 made `dopbase --json admin reset-password EMAIL` set a random password and print it once, with no prompt, so `docker exec dopbase dopbase --json admin reset-password root@dopbase.com` works without `-it`. A single sign-on started on a hostname other than `DOPBASE_PUBLIC_URL` now moves to the public URL first instead of failing at the callback. The startup output no longer has the `Reporting:` line; error reporting works as before. 0.2.5 doesn't migrate the database.

Version 0.2.4 added native Windows x64 builds with a PowerShell installer, a committed `dopbase.json` that picks the server, project and environment for a repository, and secret values the server generates. `dopbase export --only` sends just the keys you name. The image sends server and Admin UI errors, traces and logs to Dopbase's Sentry; set `DOPBASE_ERROR_REPORTING=false` to turn that off. On the CLI, `dopbase client connect` is now `dopbase connect` and `DOPBASE_URL` is now `DOPBASE_SERVER`. 0.2.4 doesn't migrate the database.

Version 0.2.3 lets you choose how often revealing secrets, minting tokens and backups ask for your password, with `DOPBASE_REAUTH_INTERVAL_MINUTES` from 1 to 1440 minutes. The prompt is off by default now. Set `DOPBASE_REAUTH_INTERVAL_MINUTES=10` to keep what 0.2.2 did. New projects start with `local`, `stag` and `prod` environments.

It also fixes single sign-on re-authentication with providers such as Google, lets `dopbase backup` and `dopbase restore` wait up to 15 minutes, and files personal token records in the audit log under their project. 0.2.3 doesn't migrate the database.

Version 0.2.2 added `dopbase run --command` for shell strings and opt-in secret references such as `${DB_PASS}`. The server stopped running in the background, which doesn't change this image, and the **Editor** view became opt-in with `DOPBASE_SECRET_EDITOR=true`. It migrates the database, and 0.2.1 won't start on that volume afterwards.

Version 0.2.1 added file secrets, such as a `.pem` key, which `dopbase run --mount` hands to a command as a temporary file. It also counts wrong passwords per email and client address, and five of them pause sign-in for 5 minutes.

Version 0.2.0 added roles, grants, and groups, so you can give people access per project or per environment. Personal tokens let scripts and AI agents act as their own account. People management and single sign-on are optional and off by default; turn them on with `DOPBASE_RBAC` and `DOPBASE_SSO`. Backups are encrypted.

The [changelog](https://github.com/dopbase/dopbase/blob/main/CHANGELOG.md) has the full list.

## Upgrading from 0.1.x

There is no automatic upgrade from 0.1.x. Dopbase 0.2.x does not start on a 0.1.x data directory, so pulling the new image over an old volume fails. Back up on 0.1.x, start 0.2.6 on an empty volume, and restore the backup there. Follow the [upgrade guide](https://github.com/dopbase/dopbase/blob/main/docs/self-hosting/upgrade-to-0-2.md) step by step.

## Image details

- Base image: Alpine Linux 3.24.
- Binary: for `0.2.1`, a static musl build of the 0.2.1 source made during the image build. Other tags install the official Dopbase release for the image's platform, checked against its SHA-256 checksum.
- User: `dopbase`, UID 10001. The container does not run as root.
- Port: 8840.
- Volume: `/data`.
- Entrypoint: `dopbase`, with `server start` as the default command. `docker run --rm dopbase/dopbase:0.2.6 --version` prints the version.
- Health endpoint: `GET /api/v1/health`.

## Help and security

Ask questions in [GitHub Discussions](https://github.com/dopbase/dopbase/discussions). To report a vulnerability, follow the [security policy](https://github.com/dopbase/dopbase/blob/main/SECURITY.md).

Learn more about the project at [dopbase.com](https://dopbase.com).
