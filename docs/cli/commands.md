---
title: "CLI command reference"
description: "Reference for every Dopbase CLI command: connections, authentication, projects, environments, and secret operations."
---

# Command reference

This page defines the implemented v{{version}} command surface. Dopbase does not infer a
project or environment from the current directory. Management commands receive
an environment reference directly. `run` may use a server-scoped default from
the user configuration.

For a compact table of every command, command-specific option, and example, see
the [CLI cheat sheet](./cheat-sheet).

## Connections and authentication

| Command                                | Purpose                             |
| -------------------------------------- | ----------------------------------- |
| `dopbase server setup`                 | Initialize local storage and root   |
| `dopbase server setup --web`           | Run existing browser setup          |
| `dopbase server start`                 | Run the server in this terminal     |
| `dopbase server status`                | Check the local server process      |
| `dopbase connect <SERVER>`             | Validate and save another server    |
| `dopbase connect local`                | Return to this machine's server     |
| `dopbase login`                        | Sign in or save a runner token      |
| `dopbase logout`                       | End and remove the saved login      |
| `dopbase status`                       | Show safe effective client settings |
| `dopbase access`                       | Show what you or a token can reach  |
| `dopbase update`                       | Check GitHub for a newer release    |
| `dopbase admin reset-password <email>` | Reset a user password on the server |
| `dopbase admin passcode <email>`       | Sign an account in without password |
| `dopbase admin factory-reset`          | Reset the local instance offline    |

When no server is configured, client commands use `http://localhost:8840`.
`connect` validates a new server, asks for confirmation unless `--yes` is
passed, clears the saved default project and environment, and then saves the new
server. Your login for each server stays saved, so switching back doesn't
need a new login. It refuses to switch away from a
local server that is running from the data directory, so stop that server
first; connecting to one while it runs works. It does not select a project or
environment, stop any server, or revoke browser sessions.

## Server setup

Use `dopbase server setup` for optional standalone terminal initialization. It
prompts for the root email, a masked password of 12 to 128 characters, and
confirmation when no email default is supplied. `--email EMAIL` or
`DOPBASE_ROOT_EMAIL` generates a password and prints it once without prompting;
this mode also supports global `--json`. Explicit `--email` takes precedence.

Setup accepts `--config` and `--master-key-file` with global `--data-dir`,
rejects `--server`, and leaves the server stopped. It creates no client session
and does not change the server the client uses. `dopbase init` remains the
project and environment workflow.

`server setup --web` starts the existing web flow in the terminal, including backup
restore. It accepts the `server start` listener options listed below, continues
serving after setup, and stops with Ctrl+C. `--email` or `DOPBASE_ROOT_EMAIL`
prefills the email through the printed setup link. Web setup rejects `--json`.
Listener options require `--web` when used with setup.
See [server setup](./setup) for output, recovery, and instance selection.

## Server lifecycle

Fresh startup enters existing web setup, or creates root with a generated password
when `DOPBASE_ROOT_EMAIL` is supplied. Existing instances preserve credentials.
With the web UI disabled and no email, complete CLI setup first. Interrupted
factory resets also require explicit setup. `server start` stays attached to the
terminal and stops with Ctrl+C. Its log goes to that terminal. To keep the
server running, use Docker or a service manager such as systemd.
`server status` prints whether a server is running from the data directory and
exits with status 1 when it is stopped.
See [server lifecycle](./serve) for options, a systemd unit, and examples.

`server start` accepts these options:

| Option                               | Purpose                                     |
| ------------------------------------ | ------------------------------------------- |
| `--config <FILE>`                    | Read a different server configuration file  |
| `--host <HOST>`                      | Bind to an IP address, default `127.0.0.1`  |
| `--port <PORT>`                      | Listen on a port, default `8840`            |
| `--public-url <URL>`                 | Set the URL clients use to reach the server |
| `--shutdown-grace-seconds <SECONDS>` | Set the request-drain timeout               |
| `--no-web-ui`                        | Disable the web UI for `server start`       |
| `--docs` / `--no-docs`               | Enable or disable API documentation         |
| `--master-key-file <FILE>`           | Read the master key from another file       |

The commands that managed a background server were removed. See
[removed commands](./serve#removed-commands) for what to use.

The old top-level `serve` and `stop` commands are not supported. Use
`server start`, and stop the server with Ctrl+C.

## Check for updates

`dopbase update` compares the running version against the latest release tag on
GitHub. It is informational only and never modifies the binary:

```text
dopbase {{version}} is up to date (latest release {{version}}).
```

When a newer release exists, the command prints the current version, the latest
version, and the release URL. Stop every running Dopbase server, then install
the release with:

```sh
curl -fsSL https://dopbase.com/install.sh | sh
```

On Windows, run this in PowerShell:

```powershell
irm https://dopbase.com/install.ps1 | iex
```

A binary installed with npm prints this instead, on every platform, since
running the installer would leave a second copy on `PATH`:

```sh
npm install --global dopbase@latest
```

snapd checks for a new version of the snap four times a day and installs it. To
update right away, run the command below. `dopbase update` doesn't recognize a
snap yet and prints the install script, which would leave a second copy on
`PATH`.

```sh
sudo snap refresh dopbase
```

The command exits with status 0 whether or not an update is available, and with
status 1 when the release cannot be queried. Run it with `--json` for
automation. No other command contacts GitHub.

`dopbase update` asks GitHub every time you run it, whatever
`DOPBASE_UPDATE_CHECK` says. That setting only controls whether the server
checks for releases on its own for the Status page. To keep a machine off
GitHub completely, don't run `dopbase update` there, or block
`api.github.com` at the network.

The server resolution order is:

1. A global `--server <SERVER>` argument
2. `DOPBASE_SERVER`
3. `server` in the nearest [project file](./configuration#project-file)
4. The server saved by `dopbase connect`
5. `http://localhost:8840`

`dopbase login` asks for an email and password, or, when the server has single
sign-on on, prints a link and a code to approve in the Admin UI. `--browser`
always uses the Admin UI and prints the link for you to copy, `--browser-open`
also opens it in this machine's browser, and `--password` always uses the
prompt. See [browser login](/reference/identity#browser-login).

Machine runners can save an encrypted credential with `dopbase login --token`.
CI systems and deployment platforms should inject `DOPBASE_TOKEN` from their
secret store. Authentication uses `DOPBASE_TOKEN`, then a token saved for the
project folder, then your login for the server. A saved credential is used
only when it matches the resolved server. An invalid environment credential
never falls back to a saved one.

Inside a folder with a project file, `login` asks whether to save the login
for this project only or for all projects on that server, and saves it for
the project folder when there is no terminal to ask. `logout` there removes the folder's token first.
Before either sends anything to a server that only the project file names,
Dopbase asks you to confirm that server once. See
[Tokens for one folder](./configuration#tokens-for-one-folder).

`dopbase login` and `dopbase logout` stop with exit code 1 while
`DOPBASE_TOKEN` is set. The token takes priority over a saved login, so a new
login would be ignored and a logout would leave you signed in. Unset the
variable first. To remove a saved login while keeping the variable for other
commands, run `env -u DOPBASE_TOKEN dopbase logout`. The error message prints
that command with any `--data-dir` or `--server` you passed, so you can copy
it as is.

`dopbase logout` ends a saved login on the server before it deletes the local
files, so a copy of the session token stops working. If the server can't be
reached, the files are still deleted and a warning says the session stays
valid until it expires. A saved runner token is only removed from this machine;
revoke it with `dopbase token revoke` or in the Admin UI. With `--json`,
`server_session` is `revoked`, `already_ended`, `not_reached` (the server
didn't answer), `unreadable` (the saved login was damaged) or
`not_applicable`, and `removed` is `null` when nothing was saved. When `--server` or
`DOPBASE_SERVER` points somewhere other than the server that issued the saved
login, logout ends it on the issuing server and never sends its token to the
other one. The JSON then also has `session_server`.

`dopbase status` displays the config path, resolved server and its source,
authentication source, locally identified credential type, login email, and
the saved default environment. It performs a short health check and reports
`connected (live)` or `offline (cache)` without failing when the server is
unavailable. It never displays token contents. See
[client configuration](./configuration) for the TOML schema and override
behavior.

## Environment references

Every environment belongs to one project, so an environment reference contains
all the context needed by secret, import, export, token, and run commands.

Commands accept these forms:

```text
env_482731                       # Immutable environment ID
payment-service/production      # Project name and environment name
prj_01JABCDEF1234/production    # Project ID and environment name
```

Use readable references interactively. Use immutable IDs in CI and deployment
configuration because an environment ID does not change when its project or
environment is renamed.

Project names are unique within one Dopbase server. Environment names are
unique within their project. IDs belong to the Dopbase server that created
them. An ID from one server cannot address a resource on another server.

`run`, `secret`, `import`, `export`, `env edit` and `env show` can leave the
reference out. They then use `DOPBASE_ENV`, the
[project file](./configuration#project-file), or your saved default. Where a
project is set, in the project file or with the saved default, a bare name
such as `staging` means an environment of that project.

## Set up a folder

`init` links the folder it runs in to an environment by writing a
`dopbase.json` with the server, project and environment. Commands you run
there can then leave the environment out. See
[Project file](./configuration#project-file).

```bash
dopbase init
dopbase init payment-service/development
```

Without arguments, `init` checks the server and login, then asks for a
`project/environment`. What happens next depends on what the server has:

| On the server                               | What `init` does                                                                                                            |
| ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| The environment exists                      | Links the folder. Nothing changes on the server.                                                                            |
| The project exists, the environment doesn't | If you're a project manager, asks before it creates the environment, then links the folder. Otherwise tells you to ask one. |
| You have no project with that name          | Asks before it creates the project and environment, offers to import `./.env`, then links the folder.                       |

An environment you can't open, such as a protected one, looks the same as one
that doesn't exist. To create a project, your role has to allow it.

You don't need a `.env`. If there is one and the project is new, `init` shows
how many variables it found and asks whether to import them. A check of the
key names estimates how many may be sensitive, without using or printing their
values. If you say yes, every variable is imported. Afterwards Dopbase asks
whether to delete `.env`, with Yes selected by default. It keeps the file if
it changed after Dopbase read it, and never edits `.gitignore`.

If `.env` has a line Dopbase can't read, `init` shows which one and asks
whether to create the project without the file. Enter means No, and nothing is
created.

For a project that already exists, `init` leaves `.env` alone and prints the
`dopbase import` command that adds it.

When a different project file is already in the folder, `init` asks before
replacing it. If the file already links the same environment, it stays as it
is. That includes a file without a `server`, as long as the server you saved
on this computer is the active one.

Once `init` has created something on the server, Esc or Ctrl-C at a later
question counts as No, and `init` still prints the command that runs your
application. If a `branches` entry or `DOPBASE_ENV` picks another environment
in this folder, `init` warns you and names the environment in that command.

### In scripts

Without a terminal, or with `--json`, `init PROJECT_NAME/ENVIRONMENT_NAME`
only links the folder. It exits with 1 and creates nothing when the
environment doesn't exist or you can't open it. It also exits with 1 when a
different project file is in the folder, and prints what to put in it. With
`--json` it doesn't ask about that file, even in a terminal.

Linking needs a login, or a personal token in `DOPBASE_TOKEN`. A runner token
doesn't work.

To create a project from a script, pass its secrets with `--from`:

```bash
dopbase init payment-service/development --from .env
dopbase init worker/development --from secrets.json
cat secrets.yml | dopbase init storefront/development --from - --format yaml
```

`--from` reads dotenv, JSON, YAML or TOML, and fails if the project already
exists. Dopbase checks the whole file, then creates the project, environment
and secrets in one step, so a failed request can't leave a partial project.
If a different project file is in the folder, it stays there and `init` prints
what to put in it. If `init` can't write `dopbase.json`, it warns you. The
command still exits with 0 in both cases, because the project was created.

`--from` needs a login whose role can create projects. The server refuses
personal tokens here.

`--json` output names the project file in `projectFile`. Terminal output never
includes secret values.

## Project commands

| Command                                                   | Purpose                  |
| --------------------------------------------------------- | ------------------------ |
| `dopbase project create <PROJECT_NAME>`                   | Create an empty project  |
| `dopbase project list`                                    | List accessible projects |
| `dopbase project show <PROJECT_REF>`                      | Show project metadata    |
| `dopbase project rename <PROJECT_REF> <NEW_PROJECT_NAME>` | Rename a project         |
| `dopbase project delete <PROJECT_REF>`                    | Delete a project         |

`<PROJECT_REF>` accepts an immutable project ID or project name. Deleting a project
also deletes its environments, secrets, and scoped tokens. Dopbase shows the
affected resource counts and requires confirmation. Automation must pass
`--yes`.

## Environment commands

| Command                                                                          | Purpose                                  |
| -------------------------------------------------------------------------------- | ---------------------------------------- |
| `dopbase env create <PROJECT_REF/ENVIRONMENT_NAME>`                              | Create an environment                    |
| `dopbase env clone <PROJECT_REF/SOURCE_ENVIRONMENT_NAME> <NEW_ENVIRONMENT_NAME>` | Clone secrets to a new environment       |
| `dopbase env edit <ENVIRONMENT_REF>`                                             | Edit an environment in a terminal editor |
| `dopbase env default <ENVIRONMENT_REF>`                                          | Set the run default                      |
| `dopbase env default --clear`                                                    | Clear the run default                    |
| `dopbase env list [PROJECT_REF]`                                                 | List environments                        |
| `dopbase env show <ENVIRONMENT_REF>`                                             | Show environment metadata                |
| `dopbase env rename <ENVIRONMENT_REF> <NEW_ENVIRONMENT_NAME>`                    | Rename an environment                    |
| `dopbase env delete <ENVIRONMENT_REF>`                                           | Delete an environment                    |

`dopbase env list` shows `ENVIRONMENT`, `ID`, and `UPDATED` columns. Each
`ENVIRONMENT` value uses the project and environment names, such as
`payment-service/local`. Filtering by project name or ID keeps this format.
`--json` returns the environment records with separate `projectName` and `name`
fields.

```text
ENVIRONMENT                  ID           UPDATED
payment-service/local        env_100001   2026-10-05 08:30 UTC
payment-service/production   env_100002   2026-10-05 09:00 UTC

2 environment(s)
```

Deleting an environment also deletes its secrets and scoped tokens. The
operation requires confirmation or `--yes` and is recorded in the audit log.

Clone an environment when a local, preview, or production environment should
start with the same secrets as an existing environment:

```bash
dopbase env clone payment-service/local production
dopbase env clone storefront/staging preview-42 --yes
```

The source must use `PROJECT_REF/ENVIRONMENT_NAME`. The new environment is
created in that project, so cloning across projects or servers is not
supported. Dopbase resolves the source, checks that the new name is available,
shows the source, destination, and secret count, then asks for confirmation.
`--yes` skips this confirmation but still requires a recently authenticated
human account with project manager on the project. Runner tokens and personal
tokens cannot clone environments.

Dopbase creates the destination before reading plaintext secrets. This closes
a name-conflict race without exposing source values. If export or import
fails, the CLI tries to remove the new environment and reports whether cleanup
succeeded. Secret values remain in memory and are not written to a temporary
file.

A successful clone prints every environment in the project. With `--json`, it
returns the same environment array as `dopbase env list <PROJECT_REF> --json`.
The clone copies current secret key/value pairs, and a
[file secret](/guide/projects-environments-secrets#files) stays a file. It
does not copy editor layout, tokens, audit history, IDs, or timestamps, and it
does not keep the two environments synchronized.

## Edit a whole environment

```bash
dopbase env edit payment-service/staging
dopbase env edit payment-service/staging --editor hx
dopbase env edit payment-service/staging --editor nvim --dry-run
```

`env edit` requires a terminal. With an existing login, Dopbase first checks
that the environment exists and lists its secret metadata. If it is empty,
Dopbase asks whether to add secrets; pressing Enter exits without password
confirmation or opening an editor. Existing sessions always require password
confirmation before export, or approval in the Admin UI for an account that
cannot use a password. A login completed by this command counts as
confirmation, so it does not ask twice.

Editor selection uses `--editor`, then `VISUAL`, then `EDITOR`. If none is set,
Dopbase checks for `nvim`, `vim`, `hx`, and `nano`, in that order.
Commands are split into arguments without a shell; shell expansion and pipelines are unavailable.

The editor opens the current secrets as `.env` text. On exit, Dopbase parses
the document and runs a server dry run. The preview lists added, updated, and
deleted key names without showing their values. Type `apply` to save, `edit`
to reopen the buffer, or press Enter to cancel. `--dry-run` stops after the
preview and saves nothing. Invalid documents can be reopened for correction.

Removing a line schedules that key for deletion. `KEY=` saves an empty value.
Deleting every secret requires typing the environment reference. There is no
`--yes` option, and `--json` is unavailable for this interactive command.

[File secrets](/guide/projects-environments-secrets#files) are left out of the
editor. Before it opens, Dopbase names the ones it is hiding, and saving
leaves them as they were. A line that sets the key of a hidden file secret is
refused. Change a file with `dopbase secret set <ENVIRONMENT_REF> <KEY> --file <PATH>`.

Comments, blank lines, and key ordering survive later CLI and UI sessions.
Comments are unencrypted metadata. Put credentials in values, never in
comments. Variable references and command substitutions remain literal text;
Dopbase never evaluates them.

A value with line breaks shows over several lines inside quotes, and you can
write one the same way. Single quotes keep the text exactly as it is, which
suits JSON. Double quotes read `\n`, `\r`, `\t`, `\"` and `\\`, so
`PRIVATE_KEY="first\nsecond"` works too.

The environment must remain unchanged from loading through saving. If another
user changes its secrets or layout, Dopbase stops with a conflict. Start a
fresh editing session to work from the current values. Failed or uncertain
save requests are not automatically retried. Dopbase removes the editor files
before submitting a confirmed draft. Once submission starts, an interruption
waits for the server response instead of reporting a cancellation while a save
may still commit.

### Editor security

Known editors use a protected session with isolated configuration and disabled
plugins, language servers, swap files, backups, and persistent history where
applicable. This means your usual configuration and custom mappings are not
loaded. On macOS, a `nano` alias pointing to Pico is treated as a custom
editor. A custom command, including a known editor with extra arguments,
requires acknowledgement before values are fetched. Custom editors must wait
until editing finishes; a launcher that returns immediately is unsuitable.

Dopbase uses an owner-only session directory under the active client
configuration directory's `secret-edit` folder. The directory has mode `0700`
and the `.env` file has mode `0600`. The editor receives a limited environment
without Dopbase tokens or unrelated credentials. Unsafe file replacements,
symlinks, hard links, and documents larger than 8 MiB are rejected.

Dopbase removes session files after success, cancellation, errors, Ctrl+C,
and handled termination signals. A later `env edit` invocation removes
abandoned sessions while preserving active sessions. Cleanup failures report
the remaining directory. `env edit` runs on Linux and macOS; on Windows it
stops with an error.

External editors receive plaintext. Forced termination, power loss, disk
snapshots, a compromised editor, or terminal recording can expose it. File
deletion does not guarantee forensic erasure. Read the
[security model](/reference/security#terminal-editor-sessions) for these limits.

## Secret commands

Every secret command takes an `ENVIRONMENT_REF` first. Leave it out and the
command uses `DOPBASE_ENV`, the project file, or your saved default, in the
order [client configuration](./configuration#resolution-order) gives. A key
that isn't a valid secret key name stops the command before it contacts the
server, so `dopbase secret get payment-service/staging` says that KEY is
missing instead of looking for a secret with that name.

| Command                                                                  | Purpose                                                   |
| ------------------------------------------------------------------------ | --------------------------------------------------------- |
| `dopbase secret list <ENVIRONMENT_REF>`                                  | List keys and safe metadata                               |
| `dopbase secret set <ENVIRONMENT_REF> <KEY>`                             | Create or update a value                                  |
| `dopbase secret set <ENVIRONMENT_REF> <KEY> --file <PATH>`               | Store a file as the value                                 |
| `dopbase secret set <ENVIRONMENT_REF> <KEY> --generate[=FORMAT[:BYTES]]` | Have the server make a random value                       |
| `dopbase secret get <ENVIRONMENT_REF> <KEY>`                             | Read safe metadata                                        |
| `dopbase secret get <ENVIRONMENT_REF> <KEY> --reveal`                    | Explicitly reveal a value                                 |
| `dopbase secret get <ENVIRONMENT_REF> <KEY> --reveal --output <PATH>`    | Write the value, or the original file, to a file          |
| `dopbase secret delete <ENVIRONMENT_REF> <KEY>`                          | Delete one secret                                         |
| `dopbase secret history <ENVIRONMENT_REF> <KEY>`                         | List the stored versions of a secret                      |
| `dopbase secret get <ENVIRONMENT_REF> <KEY> --version <N>`               | Read one version's metadata, or its value with `--reveal` |
| `dopbase secret rollback <ENVIRONMENT_REF> <KEY> [VERSION]`              | Restore an earlier value as a new version                 |

`secret set` securely prompts for a value when attached to a terminal. Use
`--stdin` for automation:

```bash
printf '%s' "$NEW_DATABASE_URL" | \
  dopbase secret set payment-service/staging DATABASE_URL --stdin
```

`--file` stores a file and remembers its name, in lower case with spaces
turned into `-`. A text file is stored as it
is, and a binary file as base64 text. `--file` cannot be combined with
`--stdin`, and binary data piped to `--stdin` is refused with a pointer to
`--file`:

```bash
dopbase secret set payment-service/production TLS_CERT --file ./server.pem
dopbase secret set mobile/production ANDROID_KEYSTORE --file ./release.jks
```

`secret list` adds a `FILE` column when an environment holds a file, and
`secret get` shows the file's name, size and encoding. With `--reveal`,
`-o, --output <PATH>` writes to a file only you can read instead of printing. A
file secret comes back as the original file, decoded if it was binary, and any
other secret is written as its value. An existing file is kept unless you
pass `--force`, and it is refused before the password prompt. See
[Files](/guide/projects-environments-secrets#files).

`--generate` has the server make a random value and store it. After `=` it
takes a format (`base62`, `hex`, `base64` or `base64url`) and, after a colon,
the bytes of entropy from 16 to 1024. On its own it means `base62:32`. The value
is never printed: the command shows the version and how the value was made,
and `secret get --reveal` reads it. Running it again on the same key stores a
new version, which is how you rotate a value. `--generate` cannot be combined
with `--stdin` or `--file`.

```bash
dopbase secret set payment-service/production SESSION_SECRET --generate
dopbase secret set payment-service/production WEBHOOK_SECRET --generate=hex
dopbase secret set payment-service/production PAYLOAD_KEY --generate=base64:32
```

| Kind           | `--generate`   | Value                              |
| -------------- | -------------- | ---------------------------------- |
| Token          | `base62:32`    | 43 letters and digits              |
| URL-safe token | `base64url:32` | 43 characters                      |
| Hex            | `hex:32`       | 64 characters                      |
| AES-256 key    | `base64:32`    | 44 characters, decodes to 32 bytes |
| AES-128 key    | `base64:16`    | 24 characters, decodes to 16 bytes |

A server too old to generate values refuses the request, and nothing is
stored.

Dopbase does not provide a plaintext `--value` argument. With a saved login,
`--reveal` requires interactive password confirmation on every invocation and
cannot be bypassed with `--json`, stdin, or a confirmation flag. A personal
token reveals without a prompt when it reaches read on the environment; a
names-only token is refused, and so is a runner token. A token saved for a
folder that is refused here uses your saved login instead, without the
prompt; see [tokens for one folder](./configuration#tokens-for-one-folder).
Without a terminal, set
`DOPBASE_TOKEN` to a personal token. Reveal and deletion
operations are explicit, permission-controlled, and audited. Normal human and
JSON output never contains a value.

### History and rollback

Every change to a secret is kept as a numbered version. `secret history` lists
them newest first with the change, who made it, when, and a status:

```text
$ dopbase secret history payment-service/production DATABASE_URL
VERSION   CHANGE                BY                SAVED                  STATUS
v4        rolled back from v2   ana@dopbase.com   2026-10-23 10:02 UTC   current
v3        updated               bob@dopbase.com   2026-10-22 18:40 UTC   available
v2        imported              bob@dopbase.com   2026-10-21 09:15 UTC   available
v1        created               ana@dopbase.com   2026-09-01 08:00 UTC   available

4 version(s)
```

`available` versions can be restored. `expired` versions are past the
[retention limit](/guide/projects-environments-secrets#versions-and-rollback):
Dopbase still shows who changed them and when, but no longer stores the value.
`--limit` sets the page size (1 to 200, default 50). When more versions exist,
the command for the next page, with `--before`, is printed to standard error.
`--json` prints the API page unchanged. History never contains values, and a
personal token that reads names only can read it the same way it reads
`secret list`.

`secret rollback` saves the value of an earlier version as a new version. It
never edits history, so a rollback can be rolled back too. With two values,
the second decides what they are: a number is VERSION, anything else is KEY.
So `secret rollback API_KEY 3` restores v3 in the default environment, and
`secret rollback payment-service/production API_KEY` picks a version there.
Leave out VERSION in a terminal to pick from the versions you can restore:

```bash
dopbase secret rollback payment-service/production DATABASE_URL     # pick a version
dopbase secret rollback payment-service/production DATABASE_URL 2   # roll back to v2
dopbase secret rollback payment-service/production DATABASE_URL 2 --yes
```

Before asking for confirmation, the command shows the current version, the
version being restored, and the version number the result gets. It sends the
current version with the request, so if someone changes the secret in the
meantime the server refuses the rollback instead of overwriting their change.
Without a terminal, pass both VERSION and `--yes`.

Apps read the new value the next time they fetch secrets. Processes already
started by `dopbase run` keep the old value until they restart.

To check an old value before restoring it, use
`dopbase secret get <ENVIRONMENT_REF> <KEY> --version <N> --reveal`. Like
`--reveal` on the current value, it asks for your password and is audited.

## Import and export

Import into an existing environment with:

```bash
dopbase import payment-service/staging .env.staging
dopbase import payment-service/staging secrets.json
dopbase import payment-service/staging secrets.toml
cat secrets.yml | dopbase import payment-service/staging - --format yaml
```

Import merges by default: keys in the file are created or updated, while
remote keys absent from the file remain unchanged. `--dry-run` reports the
number of additions, updates, unchanged values, and deletions without changing
server state.

Use `--replace` to make the remote environment match the file exactly. Replace
shows the keys that would be deleted and requires confirmation. Non-interactive
use also requires `--yes`.

The CLI infers JSON from `.json`, YAML from `.yaml` or `.yml`, and TOML from
`.toml`. Every other filename defaults to dotenv, which keeps names such as
`.env.production` compatible. Pass `--format <dotenv|json|yaml|toml>` to
override inference. Stdin uses `-` and always requires `--format`.

JSON, YAML, and TOML input must be one flat mapping of string keys to string
values. Nested objects or tables, arrays, numbers, booleans, dates, null
values, duplicate keys, and empty keys fail the complete import. Dotenv does
not expand variables or run command substitutions. All formats allow empty
string values but must contain at least one secret. Errors may name a key, but
never print its value.

Export requires an explicit destination:

```bash
dopbase export payment-service/staging --output .env.staging
dopbase export payment-service/staging --output secrets.json
dopbase export payment-service/staging --output secrets.toml
dopbase export payment-service/staging --stdout --format yaml
```

When the server has [secret references](/guide/secret-references) on, export
writes the values apps get, with `${KEY}` filled in. Add `--raw` to write the
values as stored, with the references left in place, for a backup or to move
secrets to another environment:

```bash
dopbase export payment-service/staging --stdout --raw
```

To export only some secrets, name them with `--only`. Repeat the flag or
separate keys with commas, as with `dopbase run --only`:

```bash
dopbase export payment-service/staging --output .env.ci --only API_KEY,DATABASE_URL
```

A named key that isn't stored stops the export before anything is written, and
an existing output file stays as it was. Add `--allow-missing` to warn about
those keys and export the rest. References are still filled in from the whole
environment, so a `DATABASE_URL` that refers to an unnamed `DB_USER` comes out
complete. With `--raw`, it keeps the `${DB_USER}` text. Only the named keys
leave the server, and the audit log records just those. A server older than
0.2.4 sends the whole environment and the CLI drops the rest, so its audit log
records every secret as exported.

To load secrets into the current shell, use shell format:

```bash
secrets=$(dopbase export payment-service/staging --stdout --format shell) &&
  eval "$secrets"
```

Capture the output first, as above. `eval "$(dopbase export ...)"` succeeds even
when the export fails, so a script would carry on without its secrets.

Shell format writes `export KEY='value'` lines with every value in single
quotes, so `$`, backticks and `\` in a value stay as they are when the output is
sourced or passed to `eval` in `sh`, `bash` or `zsh`. Line breaks are kept inside
the quotes. It refuses a value with a NUL byte or a key that isn't a shell
variable name. Dotenv output isn't safe to source: a shell expands `$` and runs
backticks inside its double quotes.

Shell format follows the name rules of `dopbase run`, because whatever `eval`
sets stays in your shell. It always leaves out reserved names such as `PATH` and
`HOME`. It leaves out names that load code, such as `PROMPT_COMMAND` and
`LD_PRELOAD`, unless `--only` names them. A warning on stderr lists what was
left out. See
[choose which secrets reach the application](/guide/run-an-application#choose-which-secrets-reach-the-application)
for the full lists. The other formats write every key as stored. A read-only
name such as `UID`, or `status` in zsh, still stops `eval` partway.

To inject secrets into an existing container, use Docker format:

```bash
dopbase export payment-service/staging --stdout --format docker |
  docker exec \
    --env-file=/dev/stdin \
    --user node \
    -w /workspace \
    container-name \
    node script.js
```

`-o, --output` and `--stdout` are mutually exclusive. File output infers its format
from the filename, while stdout defaults to dotenv. `--format` overrides either
default. Docker and shell formats are selected explicitly with
`--format docker` and `--format shell`; a `.sh` filename still gives dotenv, and
neither format is available for import or init. All output formats sort keys for stable exports.
Global `--json` controls command status output and cannot be combined with
plaintext `--stdout`.

Docker env files use raw `KEY=value` lines. Spaces and extra `=` characters are
part of the value, while quotes are also literal characters. Docker format
therefore does not quote or escape values. It rejects secrets containing line
breaks or NUL bytes because Docker env files cannot represent them safely. For
a multiline certificate or private key, use
[`dopbase run --mount`](/guide/run-an-application#give-a-command-a-file).

Place Docker's `--env-file` option before the container name. The example does
not use `-i` because Docker consumes stdin as the env file. If the program also
needs stdin, export to a temporary private file, pass its path to `--env-file`,
and remove the file after the command exits.

File export refuses to overwrite an existing path unless `--force` is passed,
before it asks for your password or fetches anything, and creates the file
with restrictive permissions where the platform supports them. Export reveals plaintext values and records access in the audit log.
Human CLI exports require interactive password confirmation. Runner tokens can
export only their assigned environment without a prompt, using `DOPBASE_TOKEN`
or an encrypted saved runner credential. A personal token exports without a
prompt when it reaches read on the environment; a names-only token is refused.
A token saved for a folder that is refused here uses your saved login
instead, without the prompt; see
[tokens for one folder](./configuration#tokens-for-one-folder).

Exports require a live server response. They never fall back to the encrypted
run cache. Authentication, network, or rendering failures leave an existing
output file untouched.

The Admin UI provides the same workflow for dotenv files, with a visual review
and dry-run summary before anything is stored. See
[import and export](/ui/import-export).

### Export in AWS CodeBuild

Install Dopbase in the build image and use a runner token scoped to the target
environment. Store a JSON secret containing a `token` field in AWS Secrets
Manager, for example under `dopbase/production`. Give the CodeBuild service role
`secretsmanager:GetSecretValue` access to that secret. CodeBuild injects it as
`DOPBASE_TOKEN` through `env.secrets-manager`:

```yaml
version: 0.2
env:
  shell: bash
  variables:
    DOPBASE_SERVER: https://example.dopbase.dev
  secrets-manager:
    DOPBASE_TOKEN: "dopbase/production:token"
phases:
  build:
    commands:
      - |
        (
          set -eu
          set +x
          secrets_dir=$(mktemp -d)
          trap 'rm -rf "$secrets_dir"' EXIT
          dopbase export env_482731 --output "$secrets_dir/.env"
          ./deploy.sh "$secrets_dir/.env"
        )
```

Replace the environment ID and deployment command with your own. The build
must be able to reach the Dopbase server. The shell exits if export fails and
removes its temporary secrets directory when the block ends. Keep `.env` out of
build logs, source control, container image layers, and ordinary build artifacts.
No `dopbase login` step is needed.

AWS Systems Manager Parameter Store is another option, using
`env.parameter-store` and the corresponding IAM permissions. See the
[AWS CodeBuild buildspec reference](https://docs.aws.amazon.com/codebuild/latest/userguide/build-spec-ref.html)
for both integrations and permissions, including KMS requirements.

## Runner tokens

Create a different token for each deployed environment:

```bash
dopbase token create payment-service/production \
  --name production-server --role runner
dopbase token create payment-service/production \
  --name deploy-job --expires-in 12h
```

| Command                                                                                          | Purpose               |
| ------------------------------------------------------------------------------------------------ | --------------------- |
| `dopbase token create <ENVIRONMENT_REF> [--name <NAME>] --role runner [--expires-in <DURATION>]` | Create a runner token |
| `dopbase token list <ENVIRONMENT_REF>`                                                           | List token metadata   |
| `dopbase token revoke <token-id>`                                                                | Revoke a token        |

Without `--name` the server picks a name such as `token-7kq2mx`. No two live
tokens in an environment share a name; a revoked or expired token's name can be
used again.
The plaintext token is displayed only once. Tokens can also be created and
revoked on an environment's Tokens tab in the [Admin UI](/ui/projects-environments).
Runner tokens always expire. Without `--expires-in` a token lasts 90 days; give
a whole number followed by `h` or `d`, up to `8760h` or `365d`. Creating one
asks you to confirm your password if you haven't signed in recently. The server
rejects expired tokens even if the client's clock is wrong. The list shows each
token's expiry and status. Tokens revoked or expired more than 30 days ago
are left out; the audit log keeps them.
A runner token can retrieve values for `dopbase run` and export them from its
assigned environment. It cannot modify secrets or access another environment.
Export audit entries identify the runner token and secret count without storing
values.

## Personal tokens

A personal token lets a script or an AI agent act as you through
`DOPBASE_TOKEN`. It reaches at most what you reach at that moment, within its
own project or environment and level, and always expires.

```bash
dopbase token personal create --name laptop-agent --level metadata \
  --project payment-service --expires-in 7d
dopbase token personal create --name siem --audit --expires-in 90d
```

| Command                                                                                                                                                | Purpose                   |
| ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------- |
| `dopbase token personal create [--name <NAME>] [--level metadata\|read\|write] [--project <REF> \| --env <ENVIRONMENT_REF>] [--expires-in <DURATION>]` | Create one of your tokens |
| `dopbase token personal create [--name <NAME>] --audit [--expires-in <DURATION>]`                                                                      | Create an audit token     |
| `dopbase token personal list`                                                                                                                          | List your tokens          |
| `dopbase token personal revoke <token-id>`                                                                                                             | Revoke one of your tokens |

Without `--name` the server picks one such as `token-7kq2mx`. None of your
live tokens can share a name, but a revoked or expired one's name is free again.
`--level` defaults to `read` and stops at your role's token limit. Leave out
`--project` and `--env` for every project you reach. `--expires-in` defaults to
your role's default and can't be `never`. `--audit` is for roles whose tokens
read the audit log, such as Auditor. The value is shown once. Tokens for AI
agent accounts are created on the [AI agents](/ui/ai-agents) page.

## Access

`dopbase access` shows your role, groups, and every grant that reaches you.
With a personal token in `DOPBASE_TOKEN`, it also shows the token's own limit,
so you can check what an agent will reach before handing it over.

| Command                                  | Purpose                                         |
| ---------------------------------------- | ----------------------------------------------- |
| `dopbase access`                         | Show your access, or the token's                |
| `dopbase access --project <PROJECT_REF>` | Show who reaches a project and its environments |
| `dopbase access --user <USER_ID>`        | Show another account's access                   |

`--project` needs project manager on the project, or `access.report`.
`--user` needs `users.view` for a person, and `agents.view_all` for an AI agent,
or `agents.view` if the agent is yours. Access is changed in the Admin UI, on a
project's [Access](/ui/project-access) page.

An AI agent's report also names its owner. An agent never gets more than its
owner, so where the owner has less, the level column shows what the agent
really gets, with the granted level in brackets.

## Audit commands

The audit log answers who performed a sensitive action, where it happened, and
when. Administrators review it on the Audit page in the Admin UI or with
`dopbase audit list`, verify its integrity from the terminal, and export it as
JSON lines for external, write-once storage:

```bash
dopbase audit list --action secret.updated
dopbase audit verify
dopbase audit verify --anchor 42:<HEAD_HASH>
dopbase audit export --output audit-2026-10-17.jsonl
dopbase --json audit verify
```

| Command                | Purpose                               |
| ---------------------- | ------------------------------------- |
| `dopbase audit list`   | Show one page of events, newest first |
| `dopbase audit verify` | Recompute the audit log's hash chain  |
| `dopbase audit export` | Stream matching records as JSON lines |

`dopbase audit list` prints a table of the newest events: time, chain
sequence, actor, action, resource, project ID, and environment ID. It takes
the same `--action`, `--project`, `--env`, and `--actor` filters as
export, and project and environment names are resolved to IDs before the
request. `--limit` sets the page size from 1 to 200 (default 50):

```bash
dopbase audit list
dopbase audit list --project storefront --env storefront/production
dopbase audit list --action secret.updated --actor admin@dopbase.com --limit 100
dopbase --json audit list --cursor <CURSOR>
```

When more events match, the command for the next page is printed to standard
error with the same filters and a `--cursor` value. Copy it as is: the cursor
is opaque, and the server does not check that it was issued for the same
filters. Standard output holds only the table, so it can be piped to `grep` or
`less`.

`--json` prints the API page unchanged, `{"items": [...], "nextCursor": ...}`,
with nothing on standard error. `nextCursor` is `null` on the last page. To
read every matching record in a script, use `dopbase audit export` instead of
paging by hand.

The table leaves out each event's metadata; `--json` includes it. You see the
events your role allows: everything with `audit.read_all`, your projects with
`audit.read`, and otherwise your own actions. Audit tokens read the log as
their account would; runner tokens and personal tokens that read project data
are refused. Audit
events never contain secret values, and the CLI does not fetch any. Control
characters and bidirectional text markers stored in an event are shown as `?`,
so a planted record cannot rewrite the lines around it in your terminal.

Every audit record stores the hash of the record before it, so a record that
was modified, removed, or inserted after the fact stands out at that point in
the log. Verification walks the records in sequence order, stops at the first
break, and reports how many records were checked before it. It reads no secret
values.

The command requires an administrator account. It exits with code `0` when the
chain is intact and `2` when it is broken, so monitoring can alert on the
result. When the chain is intact it prints the head sequence and hash, which
you can save for external anchoring, and `--json` prints the full report. Records written before the chain existed are
listed as legacy records; they carry no hashes but do not fail verification.

The chain alone cannot tell a fully rewritten log, or one whose newest records
were deleted, from an honest one. Save the head sequence and hash somewhere
outside the server and pass them back with `--anchor SEQ:HASH`: the check fails
when that record changed (`MISMATCH`) or no longer exists (`MISSING`). When
[retention](/reference/audit-events#retention) has removed records,
verification continues from the pruning anchor and reports
`Pruned through: sequence N` instead of a gap. See
[audit events](/reference/audit-events#integrity-and-verification) for what the
chain does and does not prove.

`dopbase audit export` writes one JSON object per line to standard output, or
to a file with `-o, --output <FILE>` (mode `0600`, never replacing an existing
file without `--force`). Each line is the record exactly as the audit list API
returns it, chain fields `seq`, `prevHash` and `recordHash` included, so any
exported record can later serve as an `--anchor`:

```bash
dopbase audit export > audit.jsonl
dopbase audit export --action secret.updated --limit 500
dopbase audit export --project production --env production/main
```

| Option                    | Purpose                                                     |
| ------------------------- | ----------------------------------------------------------- |
| `--action <ACTION>`       | Only records with this action, for example `secret.updated` |
| `--project <PROJECT_REF>` | Only records for this project (name or ID)                  |
| `--env <ENVIRONMENT_REF>` | Only records for this environment (`PROJECT/NAME` or ID)    |
| `--actor <ACTOR>`         | Only records for this actor (email or actor ID)             |
| `--limit <N>`             | Stop after `N` records                                      |
| `-o, --output <FILE>`     | Write to a file instead of standard output                  |
| `--force`                 | Replace an existing file at `--output`                      |

Without filters the whole log is exported by following pagination to the end.
Export requires an administrator account, reads no secret values, and leaves
standard output as raw JSON lines in every mode so it can be piped directly;
with `--output` and `--json` the summary is printed as
`{"exported":N,"path":"FILE"}` instead.

## Run a process

Pass the environment directly:

```bash
dopbase run payment-service/development -- npm run dev
```

To use a secret inside the command line itself, pass the command as one string
with `--command`, or `-c`. It runs in your shell after the secrets are loaded,
so `$NAME`, `&&` and pipes work. Use single quotes:

```bash
dopbase run payment-service/development -c 'curl -H "Authorization: Bearer $API_TOKEN" https://api.internal/health'
dopbase run payment-service/production -c 'npm run migrate && npm start'
```

See [Run a shell command](/guide/run-an-application#run-a-shell-command).

When a command needs a secret as a file, mount it. Dopbase writes the secret
to a private temporary file, puts the path where `{KEY}` appears after `--`
and in the variable, and deletes the file when the command ends. In a
`--command` string, use `"$KEY"`:

```bash
dopbase run ops/production --mount SSH_PRIVATE -- ssh -i {SSH_PRIVATE} root@203.0.113.10
dopbase run payment-service/production --mount TLS_CERT,TLS_KEY -- curl --cert {TLS_CERT} --key {TLS_KEY} https://api.internal
```

See [Give a command a file](/guide/run-an-application#give-a-command-a-file).

On an application server, save its runner token once. The token belongs to one
environment, so `run` needs no reference:

```bash
printf '%s' "$RUNNER_TOKEN" | dopbase login --token
dopbase run -- npm start
```

For CI jobs, inject `DOPBASE_TOKEN` through the pipeline's secret store:

```bash
dopbase run -- npm start
```

With a runner token, a positional reference or `DOPBASE_ENV` only checks the
token. A reference to another environment stops `run` before the child starts.
The project file's environment and the saved default are ignored.

Automation may set `DOPBASE_ENV` instead:

```bash
DOPBASE_ENV=env_482731 dopbase run -- ./payment-service
```

Interactive users may save a server-scoped default:

```bash
dopbase env default payment-service/development
dopbase run -- npm run dev
```

For other credentials, an explicit positional environment takes precedence over
`DOPBASE_ENV`, then the project file's branch entry and `environment`, then the
saved default. If none is available, `run` explains how to set the default. Use `dopbase env default --clear` to remove it. An empty
`DOPBASE_ENV` is an error and does not fall back.

Before starting the child, Dopbase writes the resolved project, environment,
immutable ID, where the environment came from (the argument, `DOPBASE_ENV`, a
branch or a file), injected key count, and whether values came from the live
server or encrypted cache to standard error. With a runner token it writes only the key
count and the source, because that output usually ends up in CI logs. With
`--command` it also names the shell. It does not print values or the
`--command` string.

Choose which secrets reach the child and which inherited values win:

```bash
dopbase run payment-service/production --only API_KEY,DATABASE_URL -- npm start
dopbase run payment-service/development --preserve-env PORT,LOG_LEVEL -- npm run dev
```

| Flag                   | Effect                                                                                         |
| ---------------------- | ---------------------------------------------------------------------------------------------- |
| `--only <KEY>`         | Inject only these keys. Repeatable and comma-separated. A key that is not stored stops the run |
| `--allow-missing`      | With `--only`, warn about keys that are not stored and start the child anyway                  |
| `--preserve-env <KEY>` | Keep the inherited value for these keys. Repeatable and comma-separated                        |
| `-c, --command <CMD>`  | Run one string in a shell with the secrets, instead of a command after `--`                    |

Without `--preserve-env`, stored values replace same-named variables inherited
from the parent process. Dopbase never injects its control variables
(`DOPBASE_TOKEN`, `DOPBASE_SERVER` and its old name `DOPBASE_URL`,
`DOPBASE_ENV`, `DOPBASE_DATA_DIR`, `DOPBASE_SECRETS_PATH`) or the shell variables `PATH`, `HOME`, `PS1`, `PS2`,
`XDG_*`, and `LC_*` from stored secrets. Names that load code, such as
`LD_PRELOAD` and `NODE_OPTIONS`, are skipped unless `--only` names them, and
are then injected with a warning. `DOPBASE_TOKEN` is also removed from
the inherited environment, so the child never receives the credential used to
contact Dopbase. See [choose which secrets reach the application](/guide/run-an-application#choose-which-secrets-reach-the-application)
for the full lists.

Every successful live retrieval refreshes the credential-bound encrypted cache.
The whole fetch has 15 seconds. After a refused or dropped connection or a 5xx
response, `run` waits half a second and tries once more. If that fails too, or
the time runs out, it uses the latest matching cache.

Cached entries do not expire, so the warning includes their fetch time and age. Authentication,
authorization, not-found, malformed-response, missing-cache, or cache-integrity
failures stop before the child starts. Once started, signals are forwarded and
the child's exit status is returned to the calling shell.

## Runtime cache maintenance

Inspect safe metadata for the active server's encrypted runtime cache:

```bash
dopbase cache list
dopbase cache list --json
```

The output includes the server URL, project and environment names, immutable
environment ID, fetch time, age, and aliases. It never includes secret names,
values, cache keys, nonces, or ciphertext.

Remove entries older than 14 days:

```bash
dopbase cache clean --dry-run
dopbase cache clean --yes
```

Set a different age with a positive whole number followed by `s`, `m`, `h`, or
`d`. An entry must be strictly older than the cutoff, so an entry exactly 14
days old is kept by the default cleanup.

```bash
dopbase cache clean --older-than 30d --yes
dopbase cache clean --all --yes
```

Only `--all` ignores age. Cleanup asks for confirmation unless `--yes` is
present. `--dry-run` never writes to the cache and does not ask for
confirmation. These commands work offline, but the active credential must be
able to unlock the cache.

## backup

Create an encrypted system-level snapshot containing all projects, environments,
secrets, runner tokens, and administrator credentials.

```bash
# Create a timestamped backup stored on the server
dopbase backup

# Create a named backup and save a copy locally
dopbase backup pre-upgrade --output ./pre-upgrade.dop

# Run with structured JSON output
dopbase backup pre-upgrade --json
```

| Argument / Flag       | Description                                                   |
| --------------------- | ------------------------------------------------------------- |
| `[name]`              | Optional name prefix (default: `dopbase_backup_<timestamp>`)  |
| `-o, --output <path>` | Download a copy of the encrypted archive to a local file path |
| `--force`             | Replace an existing file at the `--output` path               |
| `--json`              | Format results as machine-readable JSON                       |

### Operation flow

1. Dopbase contacts the server and verifies that the instance is running and reachable (`server_status: connected (live)`). With `--output`, it also refuses an existing file there unless you pass `--force`, before the server does any work.
2. The server acquires an online SQLite snapshot lock, generates `dopbase.db` and `manifest.json`, and encrypts the ZIP container using **XChaCha20-Poly1305** with the server's master key (`~/.dopbase/master.key`).
3. The encrypted `.dop` archive is stored on the server under `~/.dopbase/backups/`.
4. If `--output` was specified, the CLI streams and downloads the archive to your local device.
5. The CLI prints a confirmation and a security notice reminding you that the backup is encrypted with this instance's master key and that the master key will be required if restoring onto a new server.

> [!IMPORTANT]
> `dopbase backup` requires an active, reachable server (`server_status: connected (live)`).
> If the server is offline or disconnected, the command halts immediately.

## restore

Restore all database tables and instance configuration from a `.dop` backup archive.

```bash
# Restore on the same server (uses server's existing master key)
dopbase restore ./pre-upgrade.dop

# Restore on a new or different server (Dual-input restore with master.key file)
dopbase restore ./pre-upgrade.dop --key /path/to/source/master.key

# Restore on a new server using a 64-character hex master key
dopbase restore ./pre-upgrade.dop --key 4a2f8b9c01234567...

# First run: start without DOPBASE_ROOT_EMAIL, or use `server setup --web`
# Use the setup token printed by that target listener
dopbase restore ./pre-upgrade.dop --setup-token setup_... --yes
```

| Argument / Flag         | Description                                                                                         |
| ----------------------- | --------------------------------------------------------------------------------------------------- |
| `<path>`                | Path to the local `.dop` backup file to restore                                                     |
| `-k, --key <KEY>`       | Path to source server's `master.key` file or a 64-character hex string                              |
| `--yes`                 | Skip the destructive confirmation prompt (initialized restores still require password confirmation) |
| `--setup-token <TOKEN>` | One-time token required for first-run restore                                                       |
| `--json`                | Format results as machine-readable JSON                                                             |

### Operation flow

- **On a live, initialized server**:
  1. Verifies server status is live (`connected (live)`).
  2. Uploads the `.dop` archive to the server.
  3. Prompts for interactive confirmation (requiring typing `RESTORE`) unless `--yes` is specified.
  4. Decrypts and authenticates the archive using the provided `--key` (or the server's existing master key).
  5. If `--key` was provided, re-keys restored secret metadata to the target server's existing `~/.dopbase/master.key`.
  6. Replaces SQLite database tables, runs any pending migrations, and preserves the active administrator session.
- **A backup from Dopbase 0.1.x**: restore upgrades it to the 0.2.0 schema
  before anything else, then restores it the usual way. It prints what it left
  out and changed, and everyone signs in again. See
  [Upgrade to 0.2.0](/self-hosting/upgrade-to-0-2).
- **On a first-run uninitialized server**:
  - Start with no bootstrap email, or use `server setup --web`; restoration requires the printed one-time setup token.

> [!IMPORTANT]
> `dopbase restore` strictly requires the server to be live and connected (`server_status: connected (live)`).
> Offline restores are rejected to prevent file system races and corruption.

## Server administration

Maintenance commands open the server's database directly. They never talk to
a server over the network:

```bash
dopbase admin reset-password admin@dopbase.com
dopbase admin passcode root@dopbase.com
dopbase admin factory-reset
dopbase admin factory-reset --no-backup
```

They act on the instance in the local data directory (`--data-dir`,
`DOPBASE_DATA_DIR`, or `~/.dopbase`), so run them on the machine that hosts
the server. For a server in a container, run them inside it:

```bash
docker exec -it dopbase dopbase admin reset-password admin@dopbase.com
```

Each command prints the data directory it uses. All three refuse when this CLI
is connected to a different server, through `dopbase connect` or
`DOPBASE_SERVER`, and ask you to connect to the local instance. A connection
counts as this instance when it is the instance's public URL, or `localhost`,
`127.0.0.1`, or `::1` on the port the server listens on. If this instance is
stopped and a Dopbase server still answers at that address, it's another
server on the same port, such as a container published on it, and the
commands refuse too. With no saved connection, as in a fresh container, the
commands run. To fix a refusal,
connect to the local instance first, or set `DOPBASE_SERVER` to it for one run:

```bash
dopbase connect http://localhost:8840
DOPBASE_SERVER=http://localhost:8840 dopbase admin reset-password admin@dopbase.com
```

`admin reset-password` sets a new password in the instance's database. It
works with the server running or stopped. When the server is stopped, it holds
the instance lock while it writes, so a server can't start halfway through.
It never creates a data directory, database, or master key and never upgrades
the database. It refuses a directory with no instance, a master key that
doesn't match, and a database a newer Dopbase version has upgraded.

| Option                     | Description                                       |
| -------------------------- | ------------------------------------------------- |
| `--config <FILE>`          | Server configuration file to load (`server.toml`) |
| `--master-key-file <FILE>` | Path to the server master key file                |

The command requires an interactive terminal, prompts for a new password (12 to 128 characters), updates the stored Argon2id hash, and revokes every active session on the instance. If the server is running and too many wrong passwords paused sign-in for the account, that pause still runs out on its own.

With `--json` it asks nothing and needs no terminal, so it also works in a
script or in `docker exec` without `-it`. It sets a random password, revokes
sessions the same way, and prints the password once on stdout:

```bash
dopbase --json admin reset-password admin@dopbase.com
```

```json
{
  "email": "admin@dopbase.com",
  "password": "<generated-password>",
  "dataDir": "/srv/dopbase",
  "serverRunning": true
}
```

Save the password before you close the terminal. Terminal recordings,
redirected output and CI logs keep the printed value. If the command can't
print it, the password has still changed; run the command again to set a new
one.

`admin passcode` prints a one-time passcode and a link that signs an account
in to the Admin UI without a password. Run it on the server machine while the
server is running, as a user who can write the server's data directory:

```bash
dopbase admin passcode root@dopbase.com
dopbase admin passcode alice@dopbase.com --ttl 120
dopbase --json admin passcode root@dopbase.com
```

```text
Launch passcode for root@dopbase.com

Instance:  /srv/dopbase
Passcode:  GJZG-FLMT
Expires:   in 60 seconds (14:03:27 UTC)
Open:      https://example.dopbase.dev/launch#identity=root%40dopbase.com&passcode=GJZG-FLMT

It works once. Running this command again replaces it.
```

| Option            | Description                                                   |
| ----------------- | ------------------------------------------------------------- |
| `--ttl <SECONDS>` | How long the passcode stays valid, from 15 to 600. Default 60 |
| `--config <FILE>` | Server configuration file to load (`server.toml`)             |

The command writes a hash of the passcode into the server database, so it
never talks to the server and needs no sign-in. Being able to write the data
directory is what lets you use it. Each account has one passcode at a time,
and running the command again replaces it. The passcode sits in the link's
fragment (after `#`), which browsers never send to the server, so it stays
out of proxy and access logs.

It works for any person's account. It refuses AI agents, which sign in with
tokens only, and turned-off accounts. While single sign-on is required, only
root can use it. It also refuses when the server isn't running or the Admin UI
is off (`web_ui = false`). With `--json` it prints `email`, `passcode`,
`expiresAt`, `ttlSeconds`, `url`, and `dataDir`.

A passcode works once, and five wrong tries delete it. Each passcode issued,
and each sign-in attempt with one, is recorded in the audit log.

`admin factory-reset` also requires the server to be stopped. It displays the
exact data directory, then requires `please-wipe-out-system` and the Dopbase
root password. There is no non-interactive bypass.

By default, the reset saves the whole data directory to a timestamped ZIP next
to that directory, then removes the active data. The ZIP includes every
database, master-key, configuration, backup, log, and local CLI file stored
inside the directory. Start again to enter automatic setup on the fresh instance.
An interrupted web reset still requires explicit setup to finish its pending work.

Pass `--no-backup` to remove the data directory without creating the ZIP. The
same confirmation phrase and root password are still required.

## Structured output

Resource and metadata commands support `--json` for automation. Secret
values remain excluded unless the user explicitly selected `--reveal`,
`--stdout`, or an export destination. Errors identify the server, project,
environment, and operation when safe without including request bodies, tokens,
or plaintext values.

### Errors in JSON

With `--json`, a failed command prints one line of JSON to stderr, in the same
shape as an [API error](../reference/api):

```text
{"success":false,"error":{"PROJECT_NOT_FOUND":"The requested project was not found."}}
```

Warnings and progress can come before it on stderr, so read the last line.
Match on the code, since the message can change. An error can hold more than
one code.

| Code            | Meaning                                                      |
| --------------- | ------------------------------------------------------------ |
| `CLI_USAGE`     | An argument is missing, unknown or invalid                   |
| `CLI_CANCELLED` | You cancelled a prompt                                       |
| `CLI_ERROR`     | The command failed in the CLI, such as a file it can't write |
| Any other code  | The server refused the request, and this is the code it sent |

Some server refusals are reworded with a next step, such as a refused token in
`dopbase run`. Those are `CLI_ERROR` too.

### Exit codes

| Exit code | Meaning                                                               |
| --------- | --------------------------------------------------------------------- |
| `0`       | The command worked                                                    |
| `1`       | The command failed. `server status` also uses it for a stopped server |
| `2`       | Wrong arguments, or `audit verify` found a broken chain               |
| `130`     | You cancelled a prompt                                                |

`dopbase run` returns the exit code of the command it started.
