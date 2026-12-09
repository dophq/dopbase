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

On Windows x64, download the zip from GitHub Releases, check it against the
release's `checksums.txt`, and unpack it into a folder on your `PATH`. In
PowerShell:

```powershell
$version = (Invoke-RestMethod https://api.github.com/repos/dopbase/dopbase/releases/latest).tag_name
$base = "https://github.com/dopbase/dopbase/releases/download/$version"
$zip = "dopbase_${version}_windows_amd64.zip"
Invoke-WebRequest "$base/$zip" -OutFile $zip
Invoke-WebRequest "$base/checksums.txt" -OutFile checksums.txt
$expected = ((Select-String -Path checksums.txt -SimpleMatch "  $zip").Line -split " ")[0]
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $expected) { throw "Checksum mismatch" }
$dir = "$env:LOCALAPPDATA\Programs\Dopbase"
Expand-Archive $zip -DestinationPath $dir -Force
$path = [Environment]::GetEnvironmentVariable("Path", "User")
if (($path -split ";") -notcontains $dir) {
  [Environment]::SetEnvironmentVariable("Path", ((@($path, $dir) | Where-Object { $_ }) -join ";"), "User")
}
```

Open a new terminal so it sees the new `PATH`. Run the same steps to update;
the folder is only added to `PATH` once. There is no PowerShell installer yet.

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
Reporting:  errors, traces and logs go to Dopbase (DOPBASE_ERROR_REPORTING=false turns this off)
```

A build from source leaves the `Reporting:` line out, because it never sends
anything.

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

From an application directory with an existing `.env` file:

```bash
cd my-project
dopbase init
```

Dopbase shows the variable count and asks for a new target such as
`my-project/development`. It then creates the project and environment in one
transaction and stores every `.env` entry as an encrypted secret. After the
import, it asks whether to delete `.env`, with Yes selected by default.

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
