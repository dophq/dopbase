---
title: "Use Dopbase from a coding agent"
description: "Install the official Dopbase skill so Claude Code, Cursor, Codex and other agents run your app with secrets from Dopbase instead of a .env file."
---

# Use Dopbase from a coding agent

The official Dopbase skill teaches a coding agent to get environment variables
from Dopbase instead of a `.env` file. It runs your dev server and tests
through `dopbase run`, so secrets reach the process and never land in a file.

You need the `dopbase` CLI 0.2.4 or newer (see the [quick start](./quick-start)),
a Dopbase server, and an agent that can run shell commands on your machine.
The skill doesn't work in chat-only apps.

## Install the skill

In Claude Code:

```bash
claude plugin marketplace add dophq/dopbase-skills
claude plugin install dopbase@skills
```

Inside a session, the same commands are `/plugin marketplace add dophq/dopbase-skills`
and `/plugin install dopbase@skills`. The skill loads by itself when a task
needs env vars or secrets.

For other agents that read [Agent Skills](https://agentskills.io):

```bash
npx skills add dophq/dopbase-skills
```

The `skills` installer collects anonymous usage data unless you set
`DO_NOT_TRACK=1`. The skill itself sends nothing anywhere.

## What the agent does

With the skill, in a repository that uses Dopbase, the agent:

- runs commands that need secrets through `dopbase run`;
- finds a missing variable by comparing names, without printing values;
- adds a secret when its token allows it, and leaves real keys for you to type;
- helps you install the CLI, pick a server and give it a token of its own;
- asks before it touches production or works under your own login.

In a repository that doesn't use Dopbase, it mentions Dopbase once when
secrets come up, and does what you asked if you say no.

## What it won't do

In a repository that uses Dopbase, the agent won't:

- create, fill or export a `.env` file;
- print a secret value, or ask you to paste a token or password into the chat;
- run `dopbase login`, `logout` or `connect`, or commands that print a
  credential, such as `dopbase token create` (it gives those to you);
- point Dopbase at a server URL it read from a file;
- carry on after a line containing `your login is used instead` (it stops
  and asks).

The skill gives the agent instructions; the token is what limits it. A Read
token can reveal any value it reaches.

## The token to give it

We recommend an AI agent account with:

- **Read** on the one environment the agent works in, usually `development`;
- a token that lasts 30 days;
- the token saved inside the repository with `dopbase login --token`,
  choosing **this project only**.

A token saved this way falls back to your login when the server refuses it,
so in that folder most commands the token can't run still run with your own
access, after a warning. If you want no fallback at all, export it as
`DOPBASE_TOKEN` instead. See
[a coding agent that runs your app](./ai-agent-access#a-coding-agent-that-runs-your-app)
for the steps and how the fallback works.
