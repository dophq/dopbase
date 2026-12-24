---
title: "Give AI agents scoped access to projects"
description: "Give an AI coding agent its own Dopbase token with Names only, Read or Write on the projects and environments it needs, and see how a folder token falls back."
---

# AI agent access

An AI coding agent often needs something from Dopbase. It may need to run your
app or tests with real values, or only to know how a project is configured:
which variables exist in each environment, which ones the code references but
nobody has set, what belongs in `.env.example`. Give it a token of its own,
limited to the projects, environments and level you choose.

There are two kinds of token:

| Use                                                         | When                                                             |
| ----------------------------------------------------------- | ---------------------------------------------------------------- |
| [A shared AI agent account](#use-a-shared-ai-agent-account) | An agent needs its own identity, owned by a person               |
| [Your own personal token](#use-your-personal-token)         | A script or agent on your machine works on your projects, as you |

Either way, the token never reaches more than its account does, and you can
revoke it at any time. For an agent that works in your repository, start with
[a coding agent that runs your app](#a-coding-agent-that-runs-your-app). To
install the official skill that teaches agents to work this way, see
[Use Dopbase from a coding agent](./coding-agents).

## What an agent can do

An agent can do what its token's level allows wherever the token is granted,
and never more than its account: **Names only**, **Read** or **Write**. Give
it the lowest level that does the job, on the smallest scope:

| The agent                                                       | Level                       | Scope                      |
| --------------------------------------------------------------- | --------------------------- | -------------------------- |
| Compares names, finds a missing variable, writes `.env.example` | **Names only** (`metadata`) | The project or environment |
| Runs your dev server, tests or migrations with `dopbase run`    | **Read**                    | One environment            |
| Sets or rotates secrets                                         | **Write**                   | The environment it changes |

With Names only, the agent lists projects, environments, secret names,
versions, timestamps and the `.env` layout, and the server refuses values.

A Read token prints values with `dopbase secret get --reveal` and
`dopbase export` without a password prompt, so the agent can see every value
in its scope. Grant it on one environment, not the project: a grant on the
project reaches production too. A Write token can also set, import and roll
back secrets. For a deployed application, use an environment-scoped
[runner token](./run-an-application) instead.

::: warning Names are sensitive too
Secret names and project structure say a lot about your infrastructure. Scope
the token to the project or environment the task needs. For a
[file secret](./projects-environments-secrets#files), Names only also shows
the filename and size, such as `AuthKey_8XK2P9.p8`.
:::

## A coding agent that runs your app

This is the setup we recommend for an agent such as Claude Code, Cursor or
Codex that starts your dev server and runs your tests:

- an [AI agent account](#use-a-shared-ai-agent-account), not your own login;
- **Read** on the one environment it works in, usually `development`;
- a token that lasts 30 days, then a new one;
- the token saved for the repository with `dopbase login --token`.

The repository needs a [project file](/cli/configuration#project-file) first,
so Dopbase knows which folder the token belongs to. If it doesn't have one, sign
in as yourself, run `dopbase init` there (CLI 0.2.6 or newer) and enter the
project and environment the agent works in. Then, in the repository:

```bash
dopbase login --token
```

Choose **this project only**, then paste the token at the masked prompt. Dopbase
encrypts it under `folders/` in your Dopbase data directory, never in the
repository, and uses it in that folder and the folders below it. Outside a
folder with a project file, `login --token` replaces your own login for the
server instead, so check for the project file before you run it.

Check what the agent will reach:

```bash
dopbase status
dopbase access
```

`status` shows `AI agent token (saved for this folder)`, and `access` shows
the token's grants and limit.

### A folder token falls back to your login

When you also have a login saved for that server, Dopbase uses it whenever
the server refuses the folder token:

- A rejected, expired or revoked token (401) switches to your login for the
  rest of the command. Dopbase prints
  `this project's token was refused, so your login is used instead`.
- A token that isn't allowed to make a change (403) switches for that change.
  Dopbase prints `this project's token can't do that, so your login is used instead`.

So in a folder where your login is saved, a command the token can't run
usually still runs with your own access, after the warning.
`dopbase secret get --reveal` and
`dopbase export` count as changes here, because they send a POST request, and
they print values without a terminal or a password prompt. Only reads sent
with GET, such as `dopbase run` and `dopbase secret list`, stay refused. The
official skill stops when it sees `your login is used instead`. Other agents
may not.

### When to use DOPBASE_TOKEN instead

`DOPBASE_TOKEN` never falls back. A token in it that is invalid, expired,
revoked or not allowed to do something fails the command, whatever login you
have saved. Use it when the limit has to hold: CI, a container, a shared
machine, or an agent you don't trust to stop at the warning. See
[give the token to the agent](#give-the-token-to-the-agent).

An agent that runs as your user can still unset the variable and use your
saved login. For a limit it can't get around, run the agent where no Dopbase
login is saved, such as a container or a separate account.

## Use a shared AI agent account

An AI agent account has a name instead of an email, no password, and an owner:
the person who created it. It reaches only what it has been granted, and never
more than its owner. Disabling the owner disables the agent.

1. Open **AI agents** and choose **Add AI agent**. You become its owner. This
   needs `agents.view`, which Admins and Members have.
2. On the agent's **Access** tab, choose **Give access** and pick the level
   and the project or environment it needs. You can give your own agent
   anything you reach, up to your own level there.
3. On its **Tokens** tab, choose **New token**, pick what the token can do and
   when it expires, and confirm it's you.
4. Copy the token when it appears. Dopbase shows it once.

Agent tokens last at most 90 days. Getting a new token revokes the agent's
previous one. Before deleting yourself, delete your agents or give them another
owner.

## Use your personal token

1. Open **Account** and choose **New token** under **Personal tokens**.
2. Name it after the agent or machine, such as `laptop-agent`.
3. Pick the level and the project or environment it needs, then a short
   expiry.
4. Copy the token when it appears. Dopbase shows it once.

Or from the CLI, signed in as yourself:

```bash
dopbase token personal create --name laptop-agent --level metadata \
  --project payment-service --expires-in 7d
```

Personal tokens start with `dpp_`. The token acts as you: if you lose access to
the project, so does the token.

## Give the token to the agent

To save the token for a repository, see
[a coding agent that runs your app](#a-coding-agent-that-runs-your-app). To
use it with no fallback, keep it in a password manager or a secret store, and
load it into the agent's shell before it starts, outside the conversation:

```bash
export DOPBASE_SERVER=https://example.dopbase.dev
export DOPBASE_TOKEN="$AI_AGENT_TOKEN"

dopbase access
```

`dopbase access` shows the account, its grants, and the token's own limit, so
you can check what the agent will reach. Don't commit the token, put it in a
repository `.env` file, paste it into a prompt, or log it.

## Inspect configuration

The agent uses normal CLI commands. JSON output is easier for tools to parse:

```bash
dopbase --json project list
dopbase --json env list payment-service
dopbase --json secret list payment-service/staging
dopbase --json secret get payment-service/staging DATABASE_URL
```

With Names only, these return identifiers, names, versions, and timestamps,
never a value. With `DOPBASE_TOKEN`, an invalid, expired, or revoked token
fails without falling back to your login. A token saved for a folder
[falls back](#a-folder-token-falls-back-to-your-login).

For example, ask a coding agent:

```text
Find every environment variable referenced by this repository. Compare those
names with payment-service/staging in Dopbase and report missing or unused
names. Use metadata commands only. Do not attempt to reveal or change secrets.
```

## What a token is refused

A token is refused anything above its level or outside its grants. In
`DOPBASE_TOKEN`, a Names only token is refused all three of these, and a Read
token only the last:

```bash
dopbase secret get payment-service/staging DATABASE_URL --reveal
dopbase run payment-service/staging -- npm test
printf '%s' 'replacement' | \
  dopbase secret set payment-service/staging DATABASE_URL --stdin
```

Saved for a folder, a refused command other than `dopbase run` goes through
with your login, after the warning.

No personal token manages people, grants, projects, or other tokens, whatever
its level. Don't swap in a human session to get around these limits.

## Revoke access

Revoke your own tokens on the **Account** page or with
`dopbase token personal revoke`. Revoke an agent's by getting it a new token or
deleting the agent on **Users**. Removing a grant cuts the token off on its next
request. Revoke a token as soon as it may have been exposed.

See [identity and access](/reference/identity#personal-tokens) for the full
rules.
