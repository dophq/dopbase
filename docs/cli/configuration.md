---
title: "CLI client configuration (dopbase.toml)"
description: "How the Dopbase CLI stores its global settings and logins, reads a project file, and picks the server, environment and credential for each command."
---

# Client configuration

Dopbase keeps your server, logins and an optional default environment in a
global configuration in your home folder. A repository can also carry a
[project file](#project-file), `dopbase.json` or `dopbase.toml`, that picks
the server, project and environment for commands run inside it.

## Default local server

When no server is configured, the CLI uses:

```text
http://localhost:8840
```

This default is implicit. Client commands can use it without a configuration
file. Setup and startup create a missing `dopbase.toml` with commented examples.
Startup also recreates missing reference files for an initialized instance. The examples leave
the implicit local connection and unset default environment unchanged.

If a configured remote server is unavailable, Dopbase fails clearly. It never
falls back to localhost, Cloud, or another server.

## Configuration file

The per-user locations are:

```text
macOS and Linux: ~/.dopbase/dopbase.toml
Windows:         %USERPROFILE%\.dopbase\dopbase.toml
```

Releases up to 0.2.3 called this file `config.toml`. Dopbase no longer reads
it, so after upgrading run `dopbase connect <URL>` and
`dopbase env default` again. You can delete the old file.

Use the global `--data-dir <dir>` option or `DOPBASE_DATA_DIR` to relocate this
file together with the default server data. The CLI option takes precedence
over the environment variable.

The generated file describes every client setting with commented examples.
Existing files stay untouched during setup and server startup. When `connect` or
`env default` saves settings, Dopbase writes the reference at the top and the
active settings below `# Saved client settings`. Edit active settings there
instead of uncommenting an example for the same key.

The v{{version}} schema contains only non-secret client state:

```toml
version = 2
server = "https://example.dopbase.dev"
project = "payment-service"
environment = "development"
```

`server` is omitted when the implicit local server is active. Dopbase
writes configuration atomically and restricts file permissions to the current
user where the platform supports them. Unknown keys are refused with the
key's name, so an old `server_url` line is never ignored silently.

The optional `project` and `environment` belong to `server`, or to the local
server when `server` is unset, and are ignored while another server is
active. `dopbase env default` saves both by name. With `project` set, a bare
environment name such as `staging` means `payment-service/staging`. The file
never stores secret values or authentication tokens.

## Project file

A project file links a repository to a server, a project and an environment.
Commit it, and everyone who clones the repository works against the same
targets without running `connect` or `env default`. It never holds a
token.

```json
{
  "$schema": "https://docs.dopbase.com/schema/dopbase.json",
  "server": "https://example.dopbase.dev",
  "project": "payment-service",
  "environment": "development",
  "branches": {
    "main": "production",
    "staging": "staging"
  }
}
```

The same keys work in a `dopbase.toml`:

```toml
server = "https://example.dopbase.dev"
project = "payment-service"
environment = "development"

[branches]
main = "production"
staging = "staging"
```

| Key           | What it does                                                                                 |
| ------------- | -------------------------------------------------------------------------------------------- |
| `server`      | The server for commands in this folder. `--server` and `DOPBASE_SERVER` still win            |
| `project`     | The project a bare environment name belongs to, so `staging` means `payment-service/staging` |
| `environment` | The environment commands use when you don't pass one                                         |
| `branches`    | Git branch to environment. A match wins over `environment`                                   |
| `$schema`     | Lets editors check and complete the file. Dopbase ignores it                                 |

Every key is optional. An unknown key is refused with its name, so a typo
such as `enviroment` fails instead of being ignored.

Dopbase looks for the file in the folder you run a command in, then in each
parent folder, and uses the first one it finds. When one folder has both,
`dopbase.toml` wins and Dopbase warns that it ignored `dopbase.json`. The
global `~/.dopbase/dopbase.toml` is never read as a project file.

`dopbase init` writes a `dopbase.json` into the folder it runs in, for a new
project or one that already exists, with or without a `.env`. If a different
project file is already there, it asks before replacing it. Without a
terminal, or with `--json`, it leaves the file alone and prints what to put in
it. See
[Set up a folder](./commands#set-up-a-folder).

### Branches

A branch matches on its full name first, then on the part after its last
`/`, so `release/staging` uses the `staging` entry. Dopbase reads the branch
from `.git/HEAD`, so git doesn't have to be installed. Worktrees and
submodules work. A detached HEAD matches nothing and falls through to
`environment`.

### Confirm a project's server

A cloned repository can name any server, and a token sent to the wrong one
is a leaked token. So the first time a project file points at a server this
computer hasn't used, Dopbase asks before it sends any credential:

```text
? Trust this server https://example.dopbase.dev and continue? (y/N)
```

For a plain `http://` server, the question comes after the same warning
`dopbase connect` shows: the traffic isn't encrypted.

A yes adds the server to `trusted-servers` beside `dopbase.toml`, and Dopbase
doesn't ask again. A server you already have a login or a folder token for,
or the one your global file saves, counts as confirmed, and so does the
server `dopbase init` writes into the project file. Without a terminal the command stops and tells you to
confirm it in a terminal or set `DOPBASE_SERVER`. A server from `--server`,
`DOPBASE_SERVER` or the global file is your own choice, so Dopbase never asks
about it.

`dopbase env default` refuses to run where a project file picks the server,
because the default it saves in the global file wouldn't apply there. Set
`environment` in the project file instead.

## Select a server

Select a self-hosted or Cloud server with:

```bash
dopbase connect https://example.dopbase.dev
```

`connect` accepts an absolute URL. Remote servers must use HTTPS, HTTP is
limited to `localhost` and loopback IP addresses. Dopbase normalizes the URL,
rejects embedded credentials, query strings, and fragments, then verifies that
the address is a compatible server. The new server is saved only after
validation succeeds. A failed connection leaves the previous configuration and
credential unchanged.

After validation, Dopbase asks for confirmation. A successful switch clears
the saved default project and environment, which belong to the old server.
Your login for the old server stays saved, so switching back doesn't need a
new login. When the current server is a local server running from the same
data directory, `connect` refuses to switch away from it until you stop that
server. Connecting to a running local server needs no such step. `connect`
never stops a server. If you have no login for the new server yet, sign in
after switching:

```bash
dopbase login
```

Return to the implicit local server with:

```bash
dopbase connect local
dopbase login
```

The `local` alias resolves to the public URL of the instance in the same data
directory, which is `http://localhost:8840` by default. On that default URL
Dopbase removes the `server` setting; any other public URL is saved. Your
login for the previous server stays saved either way. The local server can be
stopped when you switch: if nothing answers at its URL, Dopbase switches
anyway and asks you to start it. Something that answers but isn't a
compatible Dopbase server is still refused.

Persistent switching is rejected while `DOPBASE_SERVER` is set because that
environment variable would override the newly saved server.

## Credentials

`dopbase login` saves a login for the active server in an encrypted file
under `logins/` beside `dopbase.toml`, one file per server.
`dopbase login --token` reads an existing runner or personal token from a
masked prompt or standard input and saves it the same way. The random
32-byte key is stored separately in `session-key`. The token is never written
to `dopbase.toml`, a project file or a Dopbase server's SQLite database.

Before logins were saved per server, Dopbase kept one login in a `session`
file. The first command that needs it moves it into `logins/`.

### Tokens for one folder

Inside a folder with a project file, `login` asks whether to save the login
for this project only, or for all projects on that server. The project is
picked first. Without a terminal it saves it for the project folder, the
narrower choice. A folder token is stored under `folders/` and is used only
in that folder and the folders below it.

A folder token belongs to the server it was saved for. If the project file
later names another server, for example after a `git pull`, Dopbase doesn't
use the token there, and it doesn't count as you confirming the new server.
You're asked before anything goes to it.

A runner token saved for a folder locks it to the token's environment, which
is handy for a checkout that should only ever see `development`. When a
folder token is refused and you have a login saved for that server, Dopbase
falls back to the login and prints a line containing
`so your login is used instead`:

- A rejected or expired token (401) switches to your login for the rest of
  the command, with a warning.
- A token that isn't allowed to make a change (403) switches for that change.
  `secret get --reveal` and `export` count as changes, because they fetch
  values with a POST request, so a token that can't read values reveals and
  exports them with your login, without a password prompt. Other reads stay
  refused, such as `run`, `secret list` and `secret get` without `--reveal`.
- A command that needs a person, such as `secret list` or `token create`,
  uses your login when the folder holds a runner token. `run` and `export`
  use the runner token and stay limited to its environment.

`DOPBASE_TOKEN` never falls back. Use it instead of a folder token when a
script or agent must never act with your login.

`dopbase logout` in such a folder removes the folder token first. Run it
again to log out of the server itself.

The encrypted payload also caches the normalized administrator email so
`dopbase status` can identify the login without contacting the server. Older
sessions remain valid but show an unknown email until the next login.

Remote server URLs must use HTTPS. HTTP is limited to `localhost` and loopback
IP addresses, and the client does not follow redirects.

Each server keeps one login. Logging in again to the same server, with a
human account or a token, replaces it. `dopbase logout` ends a saved login on
the server, removes it, and leaves the selected server unchanged. Both `login` and `logout` stop while
`DOPBASE_TOKEN` is set, because the variable takes priority over anything
saved here.

On macOS and Linux, the data directory, `logins/` and `folders/` are mode
`0700`, and `session-key` and every saved login and folder token are mode
`0600`. On Windows, a data directory Dopbase creates can only be opened by
you, SYSTEM and Administrators, and everything in it inherits that. A folder
that already exists, such as one you made for `--data-dir`, keeps the access
it has. Keeping the key in its own file
protects a copied login file by itself, but an attacker that can read both
can decrypt the token. Use
`DOPBASE_TOKEN` when a deployment platform or CI system manages the credential.

## Encrypted run cache

`dopbase run` stores its latest successfully fetched runtime environments under
`run-cache/` beside `dopbase.toml`. Cache payloads use authenticated
XChaCha20-Poly1305 encryption and an independent random key in `run-cache-key`.
Server-derived cache filenames and lock files contain no secret values. Cache
files and the key are mode `0600` inside mode `0700` directories on Unix.

The encryption key for each server cache is derived from the local cache key,
the normalized server URL, and the exact active session or `DOPBASE_TOKEN`.
Consequently, another credential cannot unlock an existing cache, even if it
can access the same environment. A successful live run under a new credential
replaces the inaccessible cache for that server.

The cache has no automatic expiry because it exists to support extended
outages. Offline use can therefore inject values that were changed or revoked
on the unavailable server. `run` always reports cached use, its UTC fetch time,
and its age.

Each server keeps a cache per credential: one for your login, one for each
folder token, and one for `DOPBASE_TOKEN`. A run in a folder with its own
token never reads or replaces the cache your login wrote.

Use `dopbase cache list` to inspect the active server's cache without showing
secret names or values. The command reports the server URL, project,
environment, immutable environment ID, fetch time, age, and known aliases.
It reads only the cache for the active server and credential, and needs the
same login, folder token or `DOPBASE_TOKEN` that created it.

`dopbase cache clean` removes entries older than 14 days by default. Pass
`--older-than <AGE>` to choose another age, using `s`, `m`, `h`, or `d`, or
pass `--all` to remove entries regardless of age. Cleanup requires confirmation
unless `--yes` is present. `--dry-run` shows the matching entries without
writing files. Both commands support global `--json` output.

Cleanup rewrites the encrypted document atomically while holding its lock. If
the last entry is removed, Dopbase deletes that server's cache document but
keeps the local cache key and lock file. The next successful live run creates a
new document.

## Inspect effective configuration

`dopbase status` displays safe connection status:

```text
Global config:   /home/alex/.dopbase/dopbase.toml
Server:          https://example.dopbase.dev
Server status:   connected (live)
Server source:   config
Authentication:  dopbase login (saved session)
Role:            Member
Email:           alex@dopbase.com
Environment:     payment-service/development
```

It never displays a token or secret value. `dopbase --json status` returns the
same safe fields for diagnostics and automation:

```json
{
  "config_file": "/home/alex/.dopbase/dopbase.toml",
  "project_file": null,
  "server": "http://localhost:8840",
  "server_source": "default",
  "global_server": null,
  "authentication": "none",
  "identity": "none",
  "role": null,
  "email": null,
  "project": null,
  "environment": null,
  "environment_source": null,
  "server_status": "offline",
  "status_source": "cache"
}
```

The server status is `connected` with a `live` source when the health check
succeeds. It is `offline` with a `cache` source when Dopbase cannot be reached;
the remaining fields still come from safe local configuration and session
metadata. The health probe times out after three seconds.

`environment_source` says where the environment came from: `DOPBASE_ENV`,
`branch <name>`, or the path of the file that set it. Inside a folder with a
project file, the output also shows that file, and `global_server` names the
server the global file saves when the project file or a variable overrides
it. While a project's server isn't confirmed yet, the text output adds a
`Trusted: no` line.

The stable server-source values are `argument`, `environment`, `project`,
`config`, and `default`.

Authentication says how the CLI signed in: `dopbase login` (a saved session), a
runner, personal, or AI agent token saved with `dopbase login --token`, any of
those saved for this folder only, or a token in `DOPBASE_TOKEN`. In JSON,
`authentication` is `environment`, `folder_token`, `encrypted_session`, or
`none`, and `identity` is the kind of credential:
`admin` (a saved login session), `human`, `runner`, `personal_token`,
`ai_agent` (an agent token from before personal tokens), `unknown`, or `none`.
Dopbase reads the kind from the token prefix, so it does not confirm that the
token is valid. Environment credentials have no email in status output.

Role is the account's role as the server names it, such as `Root`, `Admin`,
`Member`, `Auditor`, `AI agent`, or a custom role. Dopbase asks the server, so
the role is only shown while it is connected; offline, it reads
`unknown (server offline)` and the JSON `role` is `null`. Runner tokens act for
one environment and have no role. A personal token reaches at most what its
role allows and often less, so run `dopbase access` to see what it reaches.

## Resolution order

The effective server is resolved in this order:

1. Global `--server <SERVER>` argument
2. `DOPBASE_SERVER`
3. `server` in the nearest project file
4. `server` in the global config
5. `http://localhost:8840`

`DOPBASE_URL` is the old name of `DOPBASE_SERVER`. While it is set, every
client command stops and tells you to use `DOPBASE_SERVER` instead.

Authentication is resolved in this order:

1. `DOPBASE_TOKEN`
2. A token saved for the project file's folder
3. Your login for the active server

An empty or invalid `DOPBASE_TOKEN` stops the command instead of falling back.
A folder token falls back to your login as described in
[Tokens for one folder](#tokens-for-one-folder).
Runner exports use the same precedence and require a live server response;
they never use the encrypted run cache.

The environment used by `dopbase run`, and by any command whose
`ENVIRONMENT_REF` you leave out, is resolved in this order:

1. Positional environment reference
2. A non-empty `DOPBASE_ENV`
3. The project file's `branches` entry for the checked-out branch
4. The project file's `environment`
5. The global default, when the effective server is the saved server

A bare name from any of these gets the project in front: the project file's
`project`, or the global one while its server is active.

A runner token skips this order. It always runs its own environment, ignores the
project file's environment and the saved default, and treats a positional
reference or `DOPBASE_ENV` as a check: one that names another environment stops
the run.

Set or clear the default with `dopbase env default <ENVIRONMENT_REF>` and
`dopbase env default --clear`. The default belongs to the saved server, so a
server override never reuses it. When `env default` runs against a server
from `--server` or `DOPBASE_SERVER`, it saves that server too and says so.

`dopbase run` names where its environment came from, so a value picked by a
branch or a file is never a surprise:

```text
Dopbase: payment-service/development (env_482731) on https://example.dopbase.dev, from /home/alex/src/payments/dopbase.json, 12 key(s), source=live
```

A stored credential is used only when its server matches the effective server.
Dopbase never sends a saved token to a server selected by an unrelated
`--server` or `DOPBASE_SERVER` override.

Command-line and environment-variable overrides affect only the current
process. The one exception is `env default`, which saves the server it used
along with the default.

## Multiple instances on one machine

Each Dopbase server instance has its own address and server-owned SQLite
database. For example, two local instances might listen on ports `8840` and
`8377`.

Only one server can be globally active, though Dopbase keeps your login for
each server you use. A project file can point a repository at another one:

```bash
dopbase connect http://localhost:8377
```

Other processes can target a different instance without changing global state:

```bash
DOPBASE_SERVER=http://localhost:8840 \
DOPBASE_TOKEN=<token-for-8840> \
dopbase run env_482731 -- ./application
```

Client preferences never belong in a server database. The client must resolve
its server before it can know which local or remote server database exists.
