---
title: "Connect the CLI to a server"
description: "Select the Dopbase server used by later client commands with dopbase connect, including the localhost default."
---

# `dopbase connect`

`dopbase connect` selects the server used by later client commands.

When no server has been selected, Dopbase uses the local default automatically:

```text
http://localhost:8840
```

You can therefore start a default local server and sign in without running
`connect` first:

```bash
dopbase server start # complete the printed setup link on fresh storage
dopbase login
```

## Connect to another server

Select a self-hosted or Cloud server:

```bash
dopbase connect https://example.dopbase.dev
dopbase connect http://dopbase.internal.example
dopbase connect 192.168.1.20:8840
```

The command normalizes the URL and verifies that it is a compatible Dopbase
server before changing machine-global state. If validation fails, the previous
server and credential remain active. The one exception is this machine's own
instance, covered under [Return to the local server](#return-to-the-local-server).

Domain names must include `http://` or `https://`. A bare domain such as
`example.dopbase.dev` is rejected with an example of the required format.
Bare IPv4 and IPv6 addresses are accepted and use HTTP by default. Add the
scheme when an IP address uses HTTPS.

The CLI prints a warning before contacting any server over HTTP because login
credentials and secrets are not protected by transport encryption. Use HTTPS
whenever possible. The client does not follow redirects, so the configured
server must be the final Dopbase URL.

Invalid hosts, malformed IP addresses, unsupported schemes, and ports outside
1 to 65535 are rejected before a network request. Each validation error shows
a valid example. A valid address that cannot be reached reports a connection
error instead, while a reachable non-Dopbase server reports a compatibility
error.

An actual server change requires a yes/no confirmation. The warning identifies
the current and destination endpoints and explains that Dopbase will clear the
saved default project and environment, which belong to the old server. Your
login for each server stays saved, so switching back doesn't mean signing in
again.

`--yes` switches without asking. Scripts and CI need it, because without a
terminal `connect` stops before it changes anything:

```bash
dopbase connect https://example.dopbase.dev --yes
```

If the current server is a local one running from the same data
directory, `connect` refuses to switch away from it and tells you to stop that
server first. Stop it, then run `connect` again. Connecting to that server, for
example with `connect local` after using a remote server, works while it
runs. `connect` never stops a server or revokes browser sessions.

Connecting does not authenticate. If you have no login saved for the new
server, sign in after switching:

```bash
dopbase login
```

## Return to the local server

Use the `local` alias:

```bash
dopbase connect local
dopbase login
```

`local` means this machine's own instance: the server configured in the same
data directory, at its public URL. That is `http://localhost:8840` unless
`server.toml` or `DOPBASE_PUBLIC_URL` sets another one. On the default URL,
Dopbase removes the configured server override and returns to the implicit
local default. Any other public URL is saved as the active server. When no
server is saved and the default URL already reaches this instance, `local`
leaves things as they are and keeps your CLI session.

The local server doesn't have to be running. If its URL refuses the
connection, Dopbase still switches after confirmation and tells you to start
it. A DNS or TLS failure still stops the switch, since it doesn't mean the
server is stopped:

```bash
dopbase connect local
dopbase server start
dopbase login
```

The same applies when you pass your own instance's URL instead of `local`,
as long as the data directory holds its database. If something else answers
at that URL and it isn't a compatible Dopbase server, the switch is refused.
Every other server must be reachable before Dopbase saves it.

`DOPBASE_SERVER` must be unset before changing the saved server. Otherwise, its
environment override would remain active instead of the newly selected server.

## Cloud uses the same command

```bash
dopbase connect <dopbase-cloud-url>
dopbase login
```

The Cloud URL has not been published. Dopbase Cloud is planned to use the same
client and REST model as a self-hosted server.

## Machine-global state

The selected server is stored in the user's global Dopbase configuration.
Logins are stored separately, one encrypted file per server. An optional
default project and environment are saved for this server only.

A repository can pick its own server with a project file, and that wins over
the one saved here while you work inside it. See
[Project file](./configuration#project-file).

Use `dopbase status` to inspect the effective server and authentication
status without displaying token contents. Read [client configuration](./configuration)
for the file format, precedence rules, and multi-instance behavior.

## Safety behavior

Once a remote server is configured, an outage causes client commands to fail.
Dopbase does not silently switch to localhost, another self-hosted server, or
Cloud. The implicit local default applies only when no server is configured or
overridden.
