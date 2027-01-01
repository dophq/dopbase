---
title: "Quick start: install and run your first app"
description: "Install Dopbase, start a local secrets server, import an existing .env file, and run an application with its secrets."
---

# Quick start

This walkthrough installs Dopbase {{version}}, starts a local server, imports an
existing `.env` file, and runs an application with its secrets.

::: warning Upgrading from 0.1.9
Dopbase {{version}} migrates an existing database when the server starts, and a
migrated database cannot go back to 0.1.9. Back up the database and
`master.key` before you upgrade. Instances that are already set up do not need
setup again. Databases and backups from unsupported earlier releases cannot be
used.
:::

## 1. Install Dopbase

The shell installer downloads the matching tar.gz archive from GitHub Releases,
shows download progress, verifies its SHA-256 checksum, and checks the binary's
version before installing it. It requires curl, tar/gzip, and either sha256sum
or shasum.

On macOS or Linux, install to `~/.local/bin`:

```bash
curl -fsSL https://dopbase.com/install.sh | sh
```

On Windows x64, in PowerShell:

```powershell
irm https://dopbase.com/install.ps1 | iex
```

The PowerShell installer downloads the zip from GitHub Releases, checks it
against the release's `checksums.txt` and runs the binary's version check, the
same way the shell installer does. It installs `dopbase.exe` in
`%LOCALAPPDATA%\Programs\Dopbase` and adds that folder to your user `PATH`.
Terminals that were already open need a restart to see it. Run the same line
to update. Windows 11 on ARM runs the AMD64 build under emulation.

If you already use Node.js, npm installs the same binary on macOS, Linux and
Windows:

```bash
npm install --global dopbase
```

npm downloads only the build for your machine, from a `@dopbase/<os>-<arch>`
package, and runs no install script, so pnpm, Bun and `--ignore-scripts` work
too. Install it globally: the binary is also the server, so it doesn't belong
in a project's dependencies. Run `npm install --global dopbase@latest` to
update.

On a Linux distribution with snapd, you can install the same binary as a snap:

```bash
sudo snap install dopbase --classic
```

`--classic` lets `dopbase run` start the programs on your machine, such as npm
or git. snapd keeps the snap up to date by itself. If you also run the server
from it, [hold its updates](/cli/serve#run-the-server-from-the-snap) so you
can back up first.

Add the reported installation directory to `PATH` if the installer asks you
to, then confirm the installation:

```bash
dopbase -v
```

Set `DOPBASE_INSTALL_DIR` to choose another directory and
`DOPBASE_VERSION` to install a specific release. Mirrors can set
`DOPBASE_REPOSITORY_URL`. An explicit
`DOPBASE_DOWNLOAD_BASE_URL` still overrides the complete release download path.

## 2. Start the server

```bash
dopbase server start
```

Fresh storage automatically enters the existing web setup flow and prints a
protected setup link. Keep this process running.

## 3. Complete setup

Open the printed setup link. Enter your root email and a password of 12 to 128
characters, then confirm it. Setup signs you into the browser and opens Projects;
the server continues serving. Existing instances skip setup and show Sign in.

For startup without browser setup:

```bash
DOPBASE_ROOT_EMAIL=admin@dopbase.com dopbase server start
```

This creates root on fresh storage and displays a generated password once. Save
it and sign in with it. Subsequent starts preserve the account and ignore the
bootstrap email. Guided terminal setup remains available through
`dopbase server setup`, followed by startup.

To restore a backup, use the web setup link without supplying a bootstrap email,
or run `dopbase server setup --web`. See [server setup](/cli/setup) for disabled
web UI settings and interrupted-reset recovery.

The default local server exposes:

```text
Dopbase {{version}}
Keep control of what they can access.

Public URL: http://localhost:8840
Bind:       127.0.0.1:8840
Admin UI:   http://localhost:8840
API:        http://localhost:8840/api/v1
Config:     ~/.dopbase
```

The same address serves the Admin UI in a browser. If root was created from an
email supplied at startup, sign in with the generated credentials. The [Admin UI guide](/ui/) covers every screen.

Keep this process running while you use the client.

## 4. Confirm the client configuration

Open another terminal. With no configured server, Dopbase uses the local
default automatically:

```bash
dopbase status
```

```text
Server:          http://localhost:8840
Server status:   connected (live)
Server source:   default
Authentication:  none (run dopbase login)
Role:            none
Email:           none
Environment:     none (set with `dopbase env default <ENVIRONMENT_REF>`)
```

No repository or global config file is required for the implicit local server.
Use [`dopbase connect <SERVER>`](/cli/connect) when targeting
another local or self-hosted instance.

## 5. Sign in

```bash
dopbase login
```

`login` authenticates with the resolved server and saves the token in the
encrypted login file for that server.

## 6. Initialize a project

From your application directory:

```bash
cd my-project
dopbase init
```

Dopbase asks for a name such as `my-project/development`, and asks before it
creates a project you don't have yet. If the folder has a `.env`, it offers to
store every entry as an encrypted secret, then asks whether to delete the
file, with Yes selected by default. You can also start without a `.env` and
add secrets later with `dopbase secret set`.

`init` writes a `dopbase.json` that links the folder to the environment. If a
teammate already set the project up, enter its name and `init` only links your
folder.

To load JSON, YAML, or TOML files, or to update an environment that already
exists, see [import and export secret files](/guide/import-env).

## 7. Run the application

Use the readable environment reference while developing:

```bash
dopbase run my-project/development -- npm start
```

Dopbase retrieves that environment and adds its secrets to the child process.
It does not write a new `.env` file to disk.

For production and staging deployments, use immutable environment IDs and
separate scoped tokens. Read [target projects and environments](/cli/environment-targeting)
for the complete workflow.
