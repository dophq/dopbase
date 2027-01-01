---
title: "Product status: what ships in latest version"
description: "What ships in Dopbase latest version: the Rust server, CLI, Admin UI, REST API, and SQLite storage in one executable, plus current operational boundaries."
---

# Product status

Dopbase {{version}} is the current release. It includes the Rust server and
CLI, the embedded Vue Admin UI, the REST API, generated OpenAPI and Swagger
documentation, and SQLite storage in one executable.

## Available in {{version}}

- Projects, environments, and individually managed secrets
- Encryption before persistence with separate master-key material
- Guided folder setup through `dopbase init`, which links an existing project
  or creates one, with an optional import of `./.env`
- dotenv, JSON, YAML, and TOML import and export through the CLI, plus Docker
  env-file and shell export, with `--only` to send just the keys you name
- A committed `dopbase.json` or `dopbase.toml` that picks the server, project
  and environment for a repository
- Secret values the server generates, from the CLI, the API and the Admin UI
- An embedded browser Admin UI covering setup, sign-in, project and
  environment management, secret management with a `.env` editor, runner
  tokens, audit events, and instance status
- Process injection through `dopbase run`, with `--only` and `--preserve-env`
  to choose which secrets reach the process
- Secret version history and rollback in the CLI and the Admin UI
- File secrets, such as `.pem` or `.jks` keys, that `dopbase run --mount`
  hands to a command as temporary files
- `dopbase run --command` to run a shell string, with pipes and `&&`, under
  the secrets
- Secret references such as `${DB_PASS}`, filled in when a process starts,
  off until `DOPBASE_SECRET_REFERENCES=true`
- Human authentication and environment-scoped runner tokens
- A password check before revealing secrets, minting tokens and backups, at an
  interval set with `DOPBASE_REAUTH_INTERVAL_MINUTES`, off by default
- Single sign-on for the Admin UI through one OpenID Connect provider, and
  browser approval for `dopbase login`
- Roles that are data: Admin, Member, Auditor, and AI agent built in, and
  custom roles that root creates
- Access granted per project and per environment, to people and to groups,
  with protected environments
- Personal tokens for scripts and AI agents, and AI agent accounts with an
  accountable owner
- An audit log each reader sees according to their role, and audit tokens for
  a SIEM
- User and AI agent management, account metadata, and last-sign-in details
- Instance status, resource health, and a root-only factory reset
- Root-only full-instance encrypted backups with account-aware restore
- Audit records in a hash chain, with `dopbase audit verify`, `list`, and
  `export`, and configurable retention
- Self-hosted binaries for macOS and Linux on AMD64 and ARM64, and for
  Windows on AMD64, and a Linux snap

## Current boundaries

The server migrates an existing database when it starts. From 0.1.10,
migrations use timestamp versions, and a database that 0.1.10 has opened
cannot go back to 0.1.9. 0.2.0 doesn't migrate a 0.1.x database at all: move
it with a backup and restore, as described in
[Upgrade to 0.2.0](/self-hosting/upgrade-to-0-2). A database that 0.2.1 has
opened cannot go back to 0.2.0, and one that 0.2.2 has opened cannot go back to
0.2.1. Releases 0.2.3 to 0.2.6 don't migrate the database, so 0.2.2 still
opens it. Back up the database and master key before you upgrade. Databases
and `.dop` backups from releases before 0.1.0 are not supported. Keep the
matching master key with every backup, and test restores before relying on
them for recovery.

Dopbase Cloud is not available yet. The current release does not include a
Windows ARM64 binary, automatic upgrades, or managed backups. The Linux snap is
the one install that updates by itself, through snapd. Windows 11 on ARM
runs the AMD64 build under emulation. Self-hosted operators remain responsible
for TLS, network access, database backups, master-key storage, monitoring,
upgrades, and incident response.

Windows has no Unix file modes. A folder Dopbase creates there for its data or
for mounted secrets can only be opened by you, SYSTEM and Administrators; a
folder that already exists keeps the access it has.
`dopbase run --command` runs its string with `cmd /C`, and Ctrl+C or
Ctrl+Break stops the server where macOS and Linux use signals.
`dopbase env edit` isn't available on Windows yet.

The source is public so anyone can inspect the implementation and report
security problems privately. Public source makes review possible, but it is not
the same as an independent security audit. Operators remain responsible for
security review, TLS, access controls, monitoring, and recovery testing.

Follow the [roadmap](/about/roadmap) for later work.
