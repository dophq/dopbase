<p align="center">
  <a href="https://dopbase.com">
    <img src="./ui/public/logo-github.svg" alt="Dopbase" width="300" />
  </a>
</p>

<p align="center">
    <b>Dopbase</b>: keep .env secrets away from AI coding agent<br/>Self-hosted, open-source secrets manager for Claude Code, Cursor, and Codex users.
</p>

<p align="center">
  <a href="https://github.com/dopbase/dopbase/releases/latest"><img src="https://img.shields.io/github/v/release/dopbase/dopbase?style=flat-square&label=release&color=863BFF" alt="Latest release" /></a>
  <a href="https://github.com/dopbase/dopbase/releases"><img src="https://img.shields.io/github/downloads/dopbase/dopbase/total?style=flat-square&color=863BFF" alt="Total release downloads" /></a>
  <a href="https://github.com/dopbase/dopbase/actions/workflows/release.yml"><img src="https://img.shields.io/github/actions/workflow/status/dopbase/dopbase/release.yml?style=flat-square&label=release" alt="Release workflow status" /></a>
  <a href="https://github.com/dopbase/dopbase/actions/workflows/codeql.yml"><img src="https://img.shields.io/github/actions/workflow/status/dopbase/dopbase/codeql.yml?branch=main&style=flat-square&label=CodeQL" alt="CodeQL scan status" /></a>
  <a href="https://sonarcloud.io/summary/new_code?id=dophq_dopbase"><img src="https://img.shields.io/sonar/quality_gate/dophq_dopbase?server=https%3A%2F%2Fsonarcloud.io&style=flat-square&label=quality%20gate" alt="SonarQube Cloud quality gate" /></a>
  <a href="https://sonarcloud.io/component_measures?id=dophq_dopbase&metric=coverage"><img src="https://img.shields.io/sonar/coverage/dophq_dopbase?server=https%3A%2F%2Fsonarcloud.io&style=flat-square" alt="Test coverage on SonarQube Cloud" /></a>
  <a href="./LICENSE"><img src="https://img.shields.io/github/license/dopbase/dopbase?style=flat-square&color=863BFF" alt="Apache 2.0 license" /></a>
  <a href="https://dopbase.com"><img src="https://img.shields.io/badge/website-dopbase.com-863BFF?style=flat-square" alt="Dopbase website" /></a>
  <a href="./docs/guide/quick-start.md"><img src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux%20%7C%20Windows-863BFF?style=flat-square" alt="Supported platforms: macOS, Linux and Windows" /></a>
  <a href="./docs/guide/quick-start.md"><img src="https://img.shields.io/badge/arch-AMD64%20%7C%20ARM64-863BFF?style=flat-square" alt="Supported architectures: AMD64 and ARM64" /></a>
</p>

<p align="center">
  <a href="#quick-start">Quick start</a> |
  <a href="#cli-reference">CLI reference</a> |
  <a href="#demo">Demo</a> |
  <a href="#why-dopbase">Why Dopbase</a> |
  <a href="https://dopbase.com/how-it-works">How it works</a> |
  <a href="https://docs.dopbase.com">Documentation</a> |
  <a href="./SECURITY.md">Security</a> |
  <a href="https://github.com/dopbase/dopbase/discussions">Discussions</a> |
  <a href="./CONTRIBUTING.md">Contributing</a> |
  <a href="./CODE_OF_CONDUCT.md">Code of conduct</a>
</p>

<p align="center">
  <img src="./assets/product-of-the-day.svg" alt="Product of the Day: Secret Manager" width="260" />
</p>

<p align="center">
  <img src="./assets/admin-ui-demo.png" alt="Dopbase Admin UI showing projects and environments with a secrets table and one temporarily revealed value" width="100%" />
</p>

<p align="center">
  <sub>The Admin UI ships inside the Dopbase executable, so there is no separate frontend to deploy.</sub>
</p>

Dopbase replaces your `.env` files. Secrets live on your own server or on
Dopbase Cloud, grouped by project and environment, and `dopbase run` hands
them to your app when it starts. An AI coding agent gets its own token that
reaches only the secrets you grant it.

> [!IMPORTANT]
> **Running 0.1.10 or earlier?** 0.2.0 won't start on a 0.1.x data
> directory. Read [Upgrading](#upgrading) before you install.

## Contents

- [Quick start](#quick-start)
- [Supported platforms](#supported-platforms)
- [Why Dopbase](#why-dopbase)
- [How it works](#how-it-works)
- [How secrets are protected](#how-secrets-are-protected)
- [Demo](#demo)
- [CLI reference](#cli-reference)
- [Upgrading](#upgrading)
- [Development](#development)
- [Security](#security), [License](#license) and [Community](#community)

## Quick start

These five steps take you from nothing installed to an app running with its
secrets. Only step 2 differs between Dopbase Cloud and your own server.

### 1. Install the CLI

On macOS or Linux:

```bash
curl -fsSL https://dopbase.com/install.sh | sh
dopbase -v
```

On Windows, download the zip from the
[latest release](https://github.com/dopbase/dopbase/releases/latest) and follow
the [Windows steps](./docs/guide/quick-start.md).

### 2. Choose a server

**Dopbase Cloud.** Sign up at [dopbase.com](https://dopbase.com), copy your
workspace URL and connect the CLI to it:

```bash
dopbase connect <WORKSPACE_URL>
```

There's nothing else to install or keep running. Go to step 3.

**Your own server.** Start one on this machine:

```bash
dopbase server start
```

The first start prints a setup link. Open it and create the root account.
Leave this terminal open; Ctrl+C stops the server. The CLI uses this local
server by default, so you don't need `connect`. To keep a server running in
the background, use the [Docker image](https://hub.docker.com/r/dopbase/dopbase)
or [systemd](./docs/cli/serve.md).

<details>
<summary>Set up without a browser</summary>

The setup link also lets you restore a backup instead of creating root. To
skip the browser, give a root email when you start the server:

```bash
DOPBASE_ROOT_EMAIL=admin@dopbase.com dopbase server start
```

It creates root and prints a generated password once, so save it. Later starts
ignore the email and keep the account. Docker, systemd or redirected output can
keep that password in logs.

`dopbase server setup` walks you through setup in the terminal.
`server setup --email` generates a password and exits, and
`server setup --web --email` prefills the browser form. With the web UI
disabled, give a root email or finish terminal setup first. An interrupted
factory reset still needs explicit setup.

</details>

### 3. Sign in

In a new terminal:

```bash
dopbase login
```

### 4. Add your project

From a folder that has a `.env` file:

```bash
cd my-app
dopbase init
```

`init` asks for a name such as `my-app/development`, creates that project and
environment, and stores every line of `.env` as an encrypted secret. Then it
offers to delete the `.env` file. It doesn't set up the server; that's step 2.

### 5. Run your app

```bash
dopbase run my-app/development -- npm start
```

Your app gets its secrets as environment variables, and no `.env` file is
written. `dopbase secret list my-app/development` shows the names you stored,
and your server's address opens the Admin UI in a browser.

Next, [import JSON, YAML or TOML files](./docs/guide/import-env.md),
[give an AI agent its own token](./docs/ui/users.md), or read the full
[quick-start guide](./docs/guide/quick-start.md).

## Supported platforms

Every release ships a native build for each of these:

| Platform | Architectures | Release archive                          |
| -------- | ------------- | ---------------------------------------- |
| macOS    | AMD64, ARM64  | `dopbase_<version>_darwin_<arch>.tar.gz` |
| Linux    | AMD64, ARM64  | `dopbase_<version>_linux_<arch>.tar.gz`  |
| Windows  | AMD64         | `dopbase_<version>_windows_amd64.zip`    |

The install script covers macOS and Linux. On Windows, download the zip and
follow the [Windows steps](./docs/guide/quick-start.md) in the quick-start
guide. There, `dopbase run --command` runs its string with `cmd /C`, so
variables are written `%NAME%`, and `dopbase env edit` isn't available yet.
Anything else can run the Docker image.

## Why Dopbase

`.env` files are convenient on one machine. They become difficult to track when a project has several developers, CI jobs, servers, and deployment environments. Dopbase is intended to add encrypted storage, individual secret records, access control, history, and audit events without requiring a large supporting infrastructure stack.

The model stays small:

```text
Project
  └── Environment
        └── Secrets
```

The server and client are built into the same `dopbase` executable:

```bash
dopbase server start
dopbase login
dopbase init
dopbase run payment-service/development -- npm start
```

A production build embeds the Vue Admin UI in that executable. By default, its
SQLite database, lock files, configuration, and local master key live under
`~/.dopbase`. Use `--data-dir` or `DOPBASE_DATA_DIR` to relocate them.

Read the [public documentation](./docs/) for the product model, CLI, self-hosting guidance, security design, and roadmap.

See [users and AI agents](./docs/ui/users.md) and [role permissions](./docs/reference/identity.md) for how access works.

## How it works

One executable carries the server and the client. The client authenticates,
fetches one environment, and injects its secrets straight into your application
process without writing a shared `.env` file to the runtime.

<p align="center">
  <img src="./assets/how-it-works.svg" alt="How Dopbase works: the client authenticates with the server, fetches one environment, and injects its secrets into an isolated application process, while the server keeps encrypted secrets and an audit history" width="100%" />
</p>

See [server and client](./docs/guide/server-client.md) for the full walkthrough.

## How secrets are protected

- Each secret value gets its own random 256-bit data key. XChaCha20-Poly1305
  encrypts the value with that key and wraps the key with the master key. The
  environment ID, secret name, and version are authenticated with the
  ciphertext, so a value moved to another row fails to decrypt.
- The 256-bit master key lives in a file outside the database. On Unix, a key
  that Dopbase generates is readable by its owner only. Dopbase doesn't check
  the permissions of a key file you supply, so restrict that file yourself. A
  copy of the database alone doesn't reveal any values.
- `dopbase run` passes one environment to your process as environment
  variables and writes no `.env` file. `--only` narrows that to the keys you
  name. The offline cache it keeps is encrypted, and opening it needs the same
  credential that fetched it.
- An AI agent token can start at names only. It can list secret names and
  compare environments, but it is refused when it reads a value or runs a
  command with secrets. Grants go per project or per environment.
- Application logs and audit events record what happened, never the values.
  The audit log is a hash chain. `dopbase audit verify` stops at the first
  record that was edited, removed, or put out of order and reports where the
  chain breaks. Deleting the newest records leaves no break; see below.

Some things are outside what Dopbase can protect:

- Once a value is injected, the process holds it in plain text. Anything that
  can read that process's environment can read the value, including an agent
  running inside it. Scope what reaches the process with `--only` and
  per-environment grants. `--only` isn't a security boundary, though: anything
  that can use your saved login or `DOPBASE_TOKEN` can run `dopbase run` again
  without it. Keep an untrusted agent away from your Dopbase credentials and
  data directory.
- Anyone who has both the database and the master key file can decrypt every
  value. Guard the master key file as closely as the secrets themselves.
- Someone who can write the database file can rewrite the whole audit chain or
  delete its newest records, and the chain still verifies. To catch that, save
  the head sequence and hash that `dopbase audit verify` prints somewhere off
  the server and check against them later with `--anchor SEQ:HASH`, or stream
  `dopbase audit export` to storage the database writer can't change. Export
  with no filters or limit, as an account with `audit.read_all`, or the copy
  leaves out events you can't see. Records written after the saved head aren't
  covered.
- If the server is down, `dopbase run` can fall back to the cache and inject
  values that were revoked in the meantime.
- You run TLS, network access, backups, and master-key storage yourself.

Read the [security model](./docs/reference/security.md) for the full design.
The [September 2026 review](./docs/security/audits/2026-09.md) was done
internally; Dopbase has not had an independent security audit yet.

## Demo

<p align="center">
  <img src="./assets/demo-dopbase-highlight.gif" alt="Dopbase demo showing the Admin UI workflow" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/dopbase/dopbase/raw/refs/heads/main/assets/demo-dopbase-1912.mp4">See full demo (MP4 download)</a>
</p>

## CLI reference

<details>
<summary>Output of <code>dopbase --help</code></summary>

```text
Dopbase keeps application secrets in one binary: run a server, store secrets per project and environment, and inject them into any command with `run`.

Usage: dopbase [OPTIONS] <COMMAND>

Commands:
  server   Set up, start and inspect a local Dopbase server
  connect  Save the server this CLI talks to, or `local` for this machine's own
  status   Show the active server, connection state, login, and default environment
  login    Authenticate with the active server
  logout   End the saved login on the server that issued it and remove it
  init     Create a project, its first environment, and import secrets
  project  Manage projects (create, list, show, rename, delete)
  env      Manage environments inside a project (create, clone, edit, list, rename, delete)
  secret   Manage secrets in an environment (list, set, get, delete, history, rollback)
  import   Bulk-import secrets into an environment from a dotenv, JSON, YAML, or TOML source
  export   Export secrets as dotenv, JSON, YAML, TOML, or a Docker env file
  token    Manage runner tokens for an environment, and your personal tokens
  access   Show what you, or the personal token in DOPBASE_TOKEN, can reach
  audit    List, export and verify the audit log (administrator only)
  run      Run a command with an environment's secrets injected as env vars
  cache    Inspect and clean the encrypted runtime cache for the active server
  admin    Offline server administration
  update   Check GitHub for a newer Dopbase release (informational only)
  backup   Create an encrypted backup snapshot of the Dopbase instance
  restore  Restore the instance from an encrypted .dop backup file
  help     Print this message or the help of the given subcommand(s)

Options:
  -v, --version
          Print the installed Dopbase version

          [alias: -V]

      --server <SERVER>
          Server for this invocation, overriding the saved server and DOPBASE_SERVER. This does not apply to local server commands

      --data-dir <DIR>
          Directory for Dopbase state and configuration

      --json
          Print machine-readable JSON instead of human-readable output, where supported

  -h, --help
          Print help (see a summary with '-h')

Quickstart:
  dopbase server setup                     # initialize the local instance once
  dopbase server start                     # start on http://localhost:8840, Ctrl+C stops it
  dopbase login                            # authenticate with the active server
  dopbase init myapp/dev --from .env       # create a project + environment from a secrets file
  dopbase secret set myapp/dev API_KEY     # prompts for the value, the web UI works too
  dopbase run myapp/dev -- node server.js  # run with secrets injected as env vars

Common server options:
  --host <HOST>    Bind host (default: 127.0.0.1)
  --port <PORT>    Listen port (default: 8840)
  --no-web-ui      Disable the web UI for server start

Run 'dopbase help <command>' for details on any command.
```

</details>

`server start` runs in the terminal until you press Ctrl+C. To keep the server
running, use the Docker image or a service manager such as systemd. See
[server lifecycle](./docs/cli/serve.md) for a systemd unit and the commands
that were removed with the background server.

## Upgrading

> [!IMPORTANT]
> **Running 0.1.10 or earlier?** There is no automatic upgrade to 0.2.0.
> Reinstalling or replacing the binary isn't enough: 0.2.0 won't start on a
> 0.1.x data directory. Back up on 0.1.x, install 0.2.0 on an empty data
> directory, and restore the backup there. Follow the
> [upgrade guide](./docs/self-hosting/upgrade-to-0-2.md) step by step.

Databases and backups from before 0.1.0 are not supported.

### Recent releases

Dopbase 0.2.0 adds roles, grants and groups, so you can give people access per
project or per environment. Personal tokens let scripts and AI agents act as
their account, AI agents are accounts with an owner, and protected environments
stay closed to project-wide grants below project manager. Single sign-on and
people management are optional features, off by default. The audit log is a
hash chain that `dopbase audit verify` checks, and backups are encrypted.
0.2.1 adds file secrets, such as a `.pem` key, which `dopbase run --mount`
hands to a command as a temporary file. 0.2.2 adds `dopbase run --command` for
shell strings and opt-in secret references such as `${DB_PASS}`. 0.2.3 makes
the password prompt before sensitive actions configurable and off by default.

Every release is described in [CHANGELOG.md](./CHANGELOG.md).

## Development

### Repository layout

| Path         | Purpose                                             | Current state               |
| ------------ | --------------------------------------------------- | --------------------------- |
| `app/`       | Rust service and command-line application           | Server and CLI              |
| `app/tests/` | Rust integration tests                              | Backend and CLI test suite  |
| `ui/`        | Vue administration interface and its unit tests     | Embedded Admin UI           |
| `docs/`      | VitePress product documentation                     | Active public specification |
| `e2e/`       | End-to-end tests for the CLI, REST API and Admin UI | Runs the release binary     |

You need **Bun** and a Rust toolchain with Rust 2024 edition support.

Install the JavaScript dependencies:

```bash
bun install
```

Scripts use the `action:target` pattern. The targets are `ui`, `app`, and
`docs`. Run an action without a target for the usual combined workflow.

| Command                | Purpose                                     |
| ---------------------- | ------------------------------------------- |
| `bun run dev`          | Start the Admin UI and Rust app together    |
| `bun run dev:ui`       | Start only the Admin UI development server  |
| `bun run dev:app`      | Start only the Rust API and CLI application |
| `bun run dev:docs`     | Start the documentation site                |
| `bun run build`        | Build the application and documentation     |
| `bun run build:ui`     | Build only the Admin UI                     |
| `bun run build:app`    | Build the release executable with its UI    |
| `bun run build:docs`   | Build only the documentation site           |
| `bun run test`         | Run the Admin UI and Rust application tests |
| `bun run test:ui`      | Run only the Admin UI tests                 |
| `bun run test:app`     | Run only the Rust application and CLI tests |
| `bun run test:e2e`     | Build the release binary and run e2e tests  |
| `bun run coverage`     | Run UI and app unit test coverage, UI first |
| `bun run coverage:ui`  | Run Admin UI coverage with Vitest and V8    |
| `bun run coverage:app` | Run Rust app coverage with cargo-llvm-cov   |

Coverage commands print a summary in the terminal and write an HTML report:
`ui/coverage/index.html` for the Admin UI and
`app/target/llvm-cov/html/index.html` for the Rust app. Open them with
`bun run coverage:ui:open` and `bun run coverage:app:open`. The Rust command
needs `cargo-llvm-cov` and the `llvm-tools-preview` component:

```bash
rustup component add llvm-tools-preview
cargo install cargo-llvm-cov --locked
```

`bun run dev` and `bun run dev:app` automatically enter setup on fresh storage.
Use a separate `DOPBASE_DATA_DIR` for development. Open the printed setup link or
supply `DOPBASE_ROOT_EMAIL` to generate credentials without browser setup.

The combined command serves the UI at `http://localhost:9000`, proxies `/api`
requests to the backend at `http://localhost:8840`, and stops both processes
when you press Ctrl-C. To serve the Admin UI and API from one executable, run
`bun run build:app` and then
`./app/target/release/dopbase server start`. App commands build the Admin UI
when the embedded assets are missing from a clean checkout.

See [CONTRIBUTING.md](./CONTRIBUTING.md) for the full setup, checks, and pull-request expectations.

### Rust test placement

Keep `app/src/` production-only. All Rust test cases belong under `app/tests/`
as integration tests. Do not add `#[cfg(test)]` modules, `#[test]`,
`#[tokio::test]`, or `*_test.rs` files anywhere under `app/src/`. Add or update
the corresponding test file in `app/tests/` instead. This keeps the production
source tree clean and makes the test boundary clear for both humans and AI
contributors.

## Security

Do not report vulnerabilities in a public issue. Follow [SECURITY.md](./SECURITY.md) to use GitHub private vulnerability reporting. Never include live credentials or private service details in a report, test, log, or screenshot.

## License

Dopbase is licensed under the [Apache License 2.0](./LICENSE). Attribution information is available in [NOTICE](./NOTICE).

## Community

[GitHub Discussions](https://github.com/dopbase/dopbase/discussions) is the place
to ask setup questions, share workflows, give feedback, and discuss feature ideas.
The welcome post links to tutorials with commands and terminal output.

Use [Issues](https://github.com/dopbase/dopbase/issues/new/choose) for reproducible
bugs and agreed implementation work. Report vulnerabilities privately through
[the security policy](./SECURITY.md).
