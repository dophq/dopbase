---
title: "Target projects and environments"
description: "Target a Dopbase project and environment explicitly or save a server-scoped default for dopbase run."
---

# Target projects and environments

You can name the environment on every command, link a repository to one
with a project file, or save a default for your account. The first one that
applies wins, in that order.

New environment IDs use six random digits, such as `env_482731`. Existing IDs
continue to work.

An environment ID is safe to include in deployment configuration, but it is
not a credential. Secret access still requires an authenticated administrator
or a runner token scoped to that environment.

The server connection is separate machine-global state. With no configured
server, Dopbase uses `http://localhost:8840`. `connect` can select another
server. See [client configuration](./configuration).

This keeps the selected environment visible at the point where secrets are
read or changed:

```bash
dopbase secret list storefront/production
dopbase import storefront/staging .env.staging
dopbase run env_482731 -- ./storefront
```

## Link a repository

Put a `dopbase.json` at the root of the repository and commit it:

```json
{
  "$schema": "https://docs.dopbase.com/schema/dopbase.json",
  "server": "https://example.dopbase.dev",
  "project": "storefront",
  "environment": "development",
  "branches": { "main": "production" }
}
```

Inside the repository, commands that take an `ENVIRONMENT_REF` can leave it
out, and a bare name means an environment of `storefront`:

```bash
dopbase run -- ./storefront           # development, or production on main
dopbase secret list                   # the same environment
dopbase secret get staging API_KEY    # storefront/staging
```

`dopbase init` writes this file for you. See
[Project file](./configuration#project-file) for every key, branch matching,
and the one-time question Dopbase asks before it sends credentials to a
server a project file names.

## Save a default

Outside a linked repository, save a default for your account:

```bash
dopbase env default storefront/development
dopbase run -- ./storefront
```

The positional reference, `DOPBASE_ENV` and a project file still take
precedence. Clear the saved value with `dopbase env default --clear`.

## Why the environment is enough

An environment belongs to exactly one project:

```text
storefront
├── development  env_482731
├── staging      env_190482
└── production   env_735104
```

The environment reference therefore identifies both the project and the set
of secrets. Commands do not need a separately selected project.

Humans can use `storefront/staging`. Deployment systems should use the
immutable environment ID so a rename cannot change what the server runs.

## Start from an existing `.env`

Connect and sign in, then bootstrap the project and first environment:

```bash
dopbase connect https://example.dopbase.dev
dopbase login
dopbase init
```

`init` asks for a name such as `storefront/development`. For a new project it
offers to import `.env`, then creates the project, environment and secrets in
one step. It writes a `dopbase.json` that links the folder to the new
environment, and offers to delete `.env`. Commit `dopbase.json` so the rest of
the team gets the same link.

If the project is already on the server, `dopbase init storefront/development`
only links the folder.

Clone the first environment when another environment should start with the
same secrets:

```bash
dopbase env clone storefront/development staging
dopbase env clone storefront/staging production
```

The clone command confirms the source, destination, and secret count before it
creates anything. It copies current secret values in memory without creating a
temporary file. A successful clone prints all environments in the project,
including each immutable ID. Keep the production and staging IDs in the
corresponding deployment configuration, not in the application repository.

Cloning creates a snapshot. Later changes to one environment do not update the
other. Use `dopbase import` when an environment needs values from a different
file instead.

## Run the same project on two servers

Assume both application servers connect to the same Dopbase server. Create a
runner token scoped to each environment:

```bash
dopbase token create storefront/production \
  --name storefront-production-server --role runner

dopbase token create storefront/staging \
  --name storefront-staging-server --role runner
```

Configure the production application server:

```bash
export DOPBASE_SERVER=https://example.dopbase.dev
export DOPBASE_TOKEN=<production-runner-token>
dopbase run env_<production-id> -- ./storefront
```

Configure the staging application server with its own environment ID and
token:

```bash
export DOPBASE_SERVER=https://example.dopbase.dev
export DOPBASE_TOKEN=<staging-runner-token>
dopbase run env_<staging-id> -- ./storefront
```

The application artifact can be identical on both servers. The environment ID
and scoped runner token determine which values reach each process. If the
staging server is accidentally given the production environment ID, its
staging token cannot access that environment and Dopbase stops before starting
the application.

For a service definition that keeps runtime settings in environment variables,
set `DOPBASE_ENV` and omit the positional reference:

```bash
export DOPBASE_ENV=env_<production-id>
dopbase run -- ./storefront
```

This is explicit deployment configuration and takes precedence over any saved
default.

## Different Dopbase servers

Environment IDs are local to the Dopbase server that created them. If two
application servers use different Dopbase instances, each deployment must set
its own `DOPBASE_SERVER`, token, and environment ID. Dopbase never silently falls
back to another server or maps IDs between servers.
