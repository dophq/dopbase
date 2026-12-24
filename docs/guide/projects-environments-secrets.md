---
title: "Projects, environments, and secrets"
description: "How Dopbase organizes application configuration: projects, environments, and individually managed secret records."
---

# Projects, environments, and secrets

Dopbase keeps its data model deliberately small. Most work happens within a
project, an environment, and a set of secrets.

## Projects

A project represents one application or service, such as `payment-service`,
`customer-portal`, or `worker`.

Projects provide the scope for environments, membership, service tokens, and
audit history. A project name should identify the application rather than the
team that happens to own it today. Names are unique within one Dopbase server,
and every project also receives an immutable ID.

Manage projects explicitly:

```bash
dopbase project create payment-service
dopbase project list
dopbase project show payment-service
```

## Environments

An environment contains the values a project needs in one context. Common
examples are `development`, `staging`, and `production`.

```text
payment-service
├── development  env_482731
├── staging      env_190482
└── production   env_735104
```

Each environment belongs to exactly one project and receives an immutable,
six-digit ID. The number is random, so IDs do not reveal creation order. The
same key can have a different encrypted value in each environment.

Create and inspect environments with:

```bash
dopbase env create payment-service/staging
dopbase env list payment-service
dopbase env show payment-service/staging
```

## Explicit targeting

Dopbase does not save an active project or environment and does not add a
configuration file to the repository. Instead, commands accept either a
readable environment reference or immutable ID:

```bash
dopbase secret list payment-service/staging
dopbase secret list env_190482
```

The environment identifies its project, so callers do not select both. Use the
readable form during interactive work and immutable IDs in deployments.

Read [target projects and environments](/cli/environment-targeting) for the
production and staging server workflow.

## Secrets

A secret is an individually managed key and encrypted value:

```text
DATABASE_URL
STRIPE_SECRET_KEY
REDIS_URL
```

Dopbase does not treat an entire `.env` file as one database value. Individual
records allow one secret to be updated, audited, versioned, revealed, or rolled
back without replacing everything else.

```bash
dopbase secret set payment-service/staging DATABASE_URL
dopbase secret get payment-service/staging DATABASE_URL
dopbase secret get payment-service/staging DATABASE_URL --reveal
```

Reading metadata does not reveal a value. Reveal operations are explicit,
permission-controlled, and audited. With a saved login, the official CLI asks
you to confirm your password every time you use `--reveal`. A
[personal token](/reference/identity#personal-tokens) with read on the
environment reveals without a prompt.

### Generated values

Dopbase can make a random value for a secret your app makes up itself: a
session or JWT secret, an API token, a database password, a webhook signing
secret or an encryption key. The value is made on the server and never shown
when you save it. Reveal the secret to copy it.

The `.env` editor in the Admin UI works differently. Its **Generate** button
makes the value in your browser and shows it, because it goes into text you are
still editing. It can also make a password of the length you choose. See
[Generate a value in the editor](/ui/managing-secrets#generate-a-value-in-the-editor).

In the Admin UI, choose **Text**, then **Generate** in **Add secret** or
**Edit value**, and pick a kind:

| Kind           | Value                              | CLI            |
| -------------- | ---------------------------------- | -------------- |
| Token          | 43 letters and digits              | `base62:32`    |
| URL-safe token | 43 characters, Base64URL           | `base64url:32` |
| Hex            | 64 characters, `0-9` and `a-f`     | `hex:32`       |
| AES-256 key    | 44 characters, decodes to 32 bytes | `base64:32`    |
| AES-128 key    | 24 characters, decodes to 16 bytes | `base64:16`    |

```bash
dopbase secret set payment-service/production SESSION_SECRET --generate
dopbase secret set payment-service/production PAYLOAD_KEY --generate=base64:32
```

To rotate a generated secret, generate it again. The new value is stored as a
new version. Running apps keep the old value until they start again. The
secret doesn't keep which kind made it (only the audit log records it), so
pick the kind again when you rotate.

A key another service gives you, such as a Stripe or AWS key, has to be pasted
in as text.

### Files

Some secrets are files: a TLS certificate, an SSH or Apple `.p8` key, an
Android keystore, a service account `.json`. A file is stored in a secret like
any other value, with its own key, versions and audit trail:

```bash
dopbase secret set payment-service/production TLS_CERT --file ./server.pem
dopbase secret set mobile/production ANDROID_KEYSTORE --file ./release.jks
```

In the Admin UI, choose **File** in **Add secret** or **Edit value**, then drop
the file on the upload box or pick it with **Choose file**.

A value is always text, so Dopbase stores a file one of two ways:

| File                                                    | Stored as                                |
| ------------------------------------------------------- | ---------------------------------------- |
| Text, such as `.pem`, `.key`, `.p8` or `.json`          | The text as it is, line endings included |
| Anything else, such as `.p12`, `.pfx`, `.jks` or `.der` | Standard base64 text, encoded by Dopbase |

Dopbase also remembers the file's name and size. The name is saved in lower
case, with spaces and other characters a URL would escape turned into `-`, so
`My JSON secrets file.json` becomes `my-json-secrets-file.json`. Listings show
the name and size in place of the masked value, and people with Names only access see them too. Any file
type is accepted. A text file can be up to 64 KB, and a binary file up to
48 KB because encoding makes it about a third larger.

To get the file back, use **Download file** in the secret's menu, or:

```bash
dopbase secret get payment-service/production TLS_CERT --reveal --output ./server.pem
```

Either way you get the bytes you uploaded. A binary file is decoded first.
`--output` writes a file only you can read and keeps an existing file unless
you pass `--force`.

A running app gets a file secret the same way as any other: `dopbase run` puts
the stored text in the variable, which is base64 for a binary file. When a
tool needs a path instead, [mount the secret as a
file](./run-an-application#give-a-command-a-file).

Typing or pasting a new value over a file secret makes it a plain secret
again. Rolling back to a version that was a file brings the file back. A
keystore's password is a separate secret: store it under its own key.

### Versions and rollback

Every save gives a secret a new version number: setting it, importing it, or
rolling it back. Dopbase keeps each version encrypted with the same envelope
encryption as the current value, so you can see who changed a secret and when,
and restore an earlier value:

```bash
dopbase secret history payment-service/staging DATABASE_URL
dopbase secret rollback payment-service/staging DATABASE_URL 3
```

A rollback saves the earlier value as a new version. If `DATABASE_URL` is at
v5 and you roll back to v3, it becomes v6 with the value of v3, and v1 to v5
stay as they were. The server does this in one transaction, so runtime clients
see either the old value or the restored one, never a partial change.

Retention keeps the value of the newest 20 versions of each secret. Older
versions keep only their metadata (the change, who made it, and when) and
show as `expired`. Change the count with `secret_history_versions` in
`server.toml`, or `DOPBASE_SECRET_HISTORY_VERSIONS`, to anything from 2 to 1000. Dopbase applies it when a secret is next saved, so lowering the count
does not remove old values from secrets that stop changing. Each retained
version takes about the size of its value plus a few hundred bytes.

Secrets that existed before version history was added start with one version
(their current value), shown as "before history". Deleting a secret, its
environment, or its project deletes the history too. Rolling back a whole
environment at once is not supported yet.

## Deletion

Deleting an environment also removes its secrets, their version history, and
its scoped tokens. Deleting a
project removes all of its environments. Dopbase shows affected resource counts
and requires confirmation or `--yes` before either operation.

## Environment inheritance

Inheritance is planned for a later release. It may allow environments to share
non-varying values through a base environment while overriding selected keys.

The final rules must stay easy to trace. Dopbase will not add inheritance if a
user cannot clearly determine which value reaches the application.
