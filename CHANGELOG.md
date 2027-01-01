# Changelog

All notable changes to Dopbase are documented in this file.

## Unreleased

### Added

- The README has a prompt that lets a coding agent set up Dopbase for a project.
  See [Set up with a prompt](README.md#set-up-with-a-prompt).
- The README links the VS Code extension, the agent skill, and the Node.js,
  Python, Go, PHP and Rust SDKs. See [Integrations](README.md#integrations).

### Fixed

- The Docker image starts in Kubernetes pods that set `runAsNonRoot: true`
  without `runAsUser`. It still runs as UID 10001, so volumes keep working.

## 0.2.6 - 2026-12-25

[Dopbase](https://dopbase.com) 0.2.6 puts the CLI on npm, and `dopbase init`
links a folder to a project you already have. The `.env` editor grows with its
text and can generate values, and `dopbase run` copes better with a slow
server. Scripts that read `--json` errors, or the JSON from `secret delete` or
`backup`, may need changes; see the breaking changes under Note. 0.2.6 doesn't
migrate the database.

### Added

- `npm install --global dopbase` installs the CLI on macOS, Linux and
  Windows. npm downloads only the build for your machine and runs no install
  script, so pnpm, Bun and `--ignore-scripts` work too. See the
  [quick start](docs/guide/quick-start.md).
- `dopbase update` tells a binary installed with npm to upgrade with
  `npm install --global dopbase@latest` instead of the install script.
- `dopbase init` links a folder to a project that already exists. It writes
  `dopbase.json` and changes nothing on the server. If the project or
  environment is missing, it asks before creating it. In scripts, pass
  `PROJECT_NAME/ENVIRONMENT_NAME`. See
  [Set up a folder](docs/cli/commands.md#set-up-a-folder).
- **Wrap lines** in the `.env` editor turns line wrapping off and on.
- **Generate** in the `.env` editor makes a password, token or key and inserts it
  at your cursor. See
  [Generate a value in the editor](docs/ui/managing-secrets.md#generate-a-value-in-the-editor).
- A [coding agent](docs/guide/coding-agents.md) page shows how to install the
  official Dopbase skill in Claude Code and other agents, what
  the agent will and won't do, and the token to give it.
- [AI agent access](docs/guide/ai-agent-access.md) now covers an agent that
  runs your app: an AI agent with Read on one environment and a 30-day token
  saved for the repository.

### Improvement

- `dopbase init` no longer needs a `.env`. It asks for the project and
  environment first, and offers the import only for a new project. If the `.env`
  has a line it can't read, you can create the project without the file.
- The error for a missing default environment now points to `dopbase init`.
- The `.env` editor grows with its text until it fills the window. Drag the bar
  under it to set the height yourself; your browser remembers it. While the
  secrets load, the placeholder is already about as tall.
- After **Save** in the `.env` editor, the summary of changes slides in above the
  text, next to the button. It used to appear under the editor. The page scrolls
  to it, and the keyboard focus moves there.
- The Admin UI downloads less than half as much on a first visit. Its pages,
  scripts and styles are now compressed. API answers never are.
- With `--json`, a wrong or missing argument prints a `CLI_USAGE` error in JSON,
  and `CLI_ERROR` messages include the cause. See
  [Errors in JSON](docs/cli/commands.md#errors-in-json).
- `dopbase audit list` and `dopbase audit export` take `--env`, like personal
  tokens. `--environment` still works.
- `dopbase logout` says when there was no saved login to remove. With `--json`,
  `removed` is then `null`.
- `dopbase token create` refuses a role other than `runner` before it contacts
  the server.
- `dopbase run` waits up to 15 seconds for a busy server instead of 5, and tries
  once more after a 5xx response or a refused or dropped connection.
- Every command now gives up connecting after 5 seconds instead of 10.

### Fixed

- Cancelling the last questions of `dopbase init` counts as No, so it still says
  what it created. It used to end with "Operation cancelled."
- In the `.env` editor and the **Value** box, the key list opens only while you
  type. Moving the cursor through a finished `${KEY}` used to open it, and it took
  over the arrow keys and Enter. Picking a key there replaces the whole name.
- Enter in the key list no longer picks a key while an input method, such as the
  one for Japanese, is still writing a word.
- The cursor in both stays on its text when a long value with references wraps.
- Undo works in both after you pick a key from the list or click **Use KEY**, and
  in the `.env` editor after Tab. It used to do nothing there, and earlier edits
  could no longer be undone. A change of more than 30,000 characters at once still
  can't be undone.
- A side sheet, such as an audit event, closes when your session expires, as
  dialogs do.
- Tab stays inside an open dialog or side sheet, and closing it returns you to the
  button that opened it. Tab used to move on to the page behind.
- The server answers 404 for a missing Admin UI script. A tab still open from
  before an update used to get the home page instead.
- After an update, browsers could keep showing an old Admin UI icon, logo or font
  for up to a year. They now keep icons and logos for an hour, and a changed font
  shows right away.
- `dopbase run` uses its encrypted cache when the connection drops while the
  secrets are downloading. It used to stop with an error.
- The docs said a read a folder token isn't allowed to make stays refused.
  `secret get --reveal` and `export` fall back to your login like a change
  does, without a password prompt. The docs now say so, and recommend
  `DOPBASE_TOKEN`, which never falls back, where that must not happen. See
  [tokens for one folder](docs/cli/configuration.md#tokens-for-one-folder).
- The README and the AI agent docs described agent tokens as names only.
  An agent token reaches what you grant it: Names only, Read or Write.

### Note

- **Breaking:** `--json` errors use the server's own code, such as
  `PROJECT_NOT_FOUND`, instead of `CLI_ERROR` with the code in the message.
- **Breaking:** `dopbase --json secret delete` prints the deleted key instead of
  `null`, and `dopbase --json env clone` prints no summary on stderr.
- **Breaking:** `dopbase --json backup --output FILE` returns `local_path`
  instead of `localPath`.
- **Breaking:** `dopbase export` and `dopbase audit export` refuse `--force`
  without `--output`. They used to ignore it.

## 0.2.5 - 2026-12-18

[Dopbase](https://dopbase.com) 0.2.5 is a small release.
`dopbase --json admin reset-password` sets a generated password without a
terminal, root on Dopbase Cloud gets a link back to the Cloud console, and
single sign-on works when a server answers on a second hostname. CLI errors
without a terminal now say what to do next. 0.2.5 doesn't migrate the
database.

### Added

- `dopbase --json admin reset-password EMAIL` sets a random password and
  prints it once in the JSON. It asks nothing and needs no terminal, so it
  works in scripts and `docker exec` without `-it`. See
  [admin commands](docs/cli/commands.md#server-administration).
- On Dopbase Cloud, root's account menu has a **Dopbase Cloud** link back to
  the Cloud console, for the plan and billing. It shows only to root and only
  on a `*.dopbase.dev` workspace, so self-hosted servers don't have it.
- `dopbase backup --force` replaces an existing `--output` file, as
  `export --force` does. `-o` now works for `--output` on `export`,
  `secret get` and `audit export`, not only on `backup`.

### Improvement

- `dopbase server start` no longer prints the `Reporting:` line. Error
  reporting works as before; the
  [environment variables](docs/cli/environment-variables.md) page covers it.
- Reading secret values without a terminal now names the token that works:
  a personal token in `DOPBASE_TOKEN` for `secret get --reveal`, a runner or
  personal token for `export`.
- A refused credential now says which one was refused (`DOPBASE_TOKEN`, the
  project's saved token or your saved login) and how to fix it. A token the
  server doesn't know reads differently from a valid token that can't run
  the command, such as a runner token on a command meant for a person.
  `dopbase run` uses the same messages.

### Fixed

- A single sign-on started on a hostname other than the public URL now
  moves to the public URL first. Before, the sign-in failed at the callback,
  because the provider returns to the public URL and the browser's sign-in
  cookie belonged to the other name. This happens when a server answers on
  two names, such as a Dopbase Cloud vault on its own domain.
- `dopbase backup --output FILE` told you to pass `--force` when FILE
  existed, a flag it didn't have, and checked only after the server had
  made the backup. `export --output` and `secret get --output` also checked
  late, after the password prompt, and `secret get` after the value had been
  revealed and logged. All three now refuse an existing file before they do
  anything else.

## 0.2.4 - 2026-12-12

[Dopbase](https://dopbase.com) 0.2.4 runs on Windows x64 and has a PowerShell
installer. A committed `dopbase.json` picks the server, project and environment
for a repository, the server can generate secret values, and
`dopbase export --only` sends just the keys you name. Release builds send
errors, traces and logs to Dopbase unless `DOPBASE_ERROR_REPORTING=false`.
Some CLI names changed, listed under **Note**. 0.2.4 doesn't migrate the
database.

### Added

- `dopbase export --only API_KEY,DATABASE_URL` writes just those secrets, in
  any format. A key that isn't stored stops the export before anything is
  written; `--allow-missing` warns and exports the rest. Only those keys leave
  the server, and the audit log records just them. The export API takes the
  same list as `?keys=`. See
  [import and export](docs/cli/commands.md#import-and-export).
- `dopbase export --format shell` writes `export KEY='value'` lines that a
  shell can `source` or `eval` without expanding `$` or running backticks in
  values. Like `dopbase run`, it leaves out reserved names such as `PATH`, and
  names that load code such as `PROMPT_COMMAND` unless `--only` names them.
- The secrets API can make a value for you: send
  `generate: { "format": "base62", "bytes": 32 }` in place of `value`. Formats
  are Base62, hex, Base64 and Base64URL, with 16 to 1024 bytes of entropy.
  The response never holds the value; reveal the secret to read it. See
  [generating a value](docs/reference/api.md#generating-a-value).
- `dopbase secret set ENV KEY --generate[=FORMAT[:BYTES]]` stores a random
  value the server makes, `base62:32` by default, and never prints it. Run it
  again to rotate the value.
- The secret dialog in the Admin UI can generate a value: choose Text, then
  Generate, and pick a kind such as Token or AES-256 key. Reveal the secret
  to copy it. See
  [generated values](docs/guide/projects-environments-secrets.md#generated-values).
- Release binaries and Docker images send server and web UI errors, traces and
  logs to Dopbase's Sentry projects. `DOPBASE_ERROR_REPORTING=false` turns it off;
  builds from source never report. The web UI downloads the reporting code only
  when reporting is on. See
  [environment variables](docs/cli/environment-variables.md).
- Windows x64 builds. Each release adds `dopbase_<version>_windows_amd64.zip`
  with `dopbase.exe`. In PowerShell,
  `irm https://dopbase.com/install.ps1 | iex` checks it against
  `checksums.txt`, installs it and adds it to your `PATH`; see
  [Quick start](docs/guide/quick-start.md). On Windows, `dopbase run` finds
  `.cmd` programs such as `npm`, `--command` runs its string with `cmd /C`,
  suggested commands are PowerShell, and Ctrl+C or Ctrl+Break stops the
  server. A command started by `dopbase run` ends with Dopbase, also when the
  console window closes, and `--mount` refuses keys named after a Windows
  device such as `CON` or `NUL`. Ctrl+C can't end Dopbase before it deletes
  the mounted files. The data folder and the `--mount` folder that Dopbase
  creates are private to you, as on macOS and Linux. `dopbase env edit` isn't
  available on Windows yet.
- A committed `dopbase.json` or `dopbase.toml` picks the server, project and
  environment for commands in that repository, with a `branches` map for git
  branches. `dopbase init` writes one. A runner token ignores its environment
  and runs its own. See
  [Project file](docs/cli/configuration.md#project-file).
- Dopbase asks once before it sends credentials to a server that only a
  project file names, and warns first when it uses plain `http://`. Without a
  terminal, the command stops instead. The server in your global file and the
  one `dopbase init` linked count as trusted.
- In a project folder, `dopbase login` can save a login or token for that
  project only, the choice it offers first. It works only with the server it
  was saved for. When the server refuses it, Dopbase falls back to your login.
- `dopbase login --token` accepts personal tokens as well as runner tokens.
- `dopbase connect --yes` switches servers without asking, so scripts and CI
  can run it. Without a terminal, `connect` used to stop and suggest `--yes`,
  which it didn't have.
- `secret`, `import`, `export`, `env edit` and `env show` can leave out
  `ENVIRONMENT_REF`, and `dopbase secret rollback API_KEY 3` works too.

### Improvement

- `dopbase env default` run against `--server` or `DOPBASE_SERVER` also saves
  that server, because the default belongs to it. It saves the project and
  environment by name, and refuses where a project file picks the server.
- `dopbase run` names the server and where its environment came from, such as
  `from argument` or the project file's path.
- `dopbase status` shows the default environment as `project/environment` and
  labels its files `Global config` and `Project config`.
- `dopbase logout` with a saved runner or personal token no longer says the
  token still works, since it may already be revoked. It names the command
  that revokes that kind of token instead.
- On the CLI approval page, **Close tab** replaces **Go back**, and the note
  for when you didn't run `dopbase login` sits under **Deny** and **Approve**
  instead of crowding the footer. When the browser won't let the page close
  the tab, it says so.
- When a server needs a newer CLI, it tells you to run `dopbase update`
  instead of a `curl` install line that doesn't work on Windows.
- The README has a table of contents, a three-step quick start from
  install to a running app, and a Docker section.

### Note

- **Breaking:** `dopbase client connect` is now `dopbase connect`, and
  `dopbase status` replaces `dopbase client status`. The old forms print the
  new name and exit with 1. See [Connect](docs/cli/connect.md).
- **Breaking:** `dopbase connect` keeps your login for each server
  instead of deleting it. Its `--json` output has `logged_in` in place of
  `session_removed`.
- **Breaking:** `~/.dopbase/config.toml` is now `~/.dopbase/dopbase.toml`, with
  `server` and `environment` keys. The old file isn't read, so run
  `dopbase connect` and `dopbase env default` again after upgrading.
- **Breaking:** `DOPBASE_URL` is now `DOPBASE_SERVER`. While the old name is
  set, every client command stops and asks you to rename it. `--json` output
  uses `server`, `previous_server` and `session_server` instead of
  `server_url`, `previous_server_url` and `session_server_url`.

### Fixed

- `dopbase server start` also stops when its database file is replaced while
  no connection is open. Before, the next connection opened the new file and
  the server carried on.
- In the Admin UI, a revealed value is hidden once you save a new value for
  that key. Before, the old value stayed on screen next to the new version.

## 0.2.3 - 2026-12-05

[Dopbase](https://dopbase.com) 0.2.3 lets you set how often sensitive actions
ask for your password, with `DOPBASE_REAUTH_INTERVAL_MINUTES`. The prompt is
off by default now, so set it to `10` to keep 0.2.2's behavior. It also fixes
single sign-on re-authentication and long CLI backups, and files personal
token records in the audit log under their project, so readers outside it no
longer see them. 0.2.3 doesn't migrate the database.

### Added

- `DOPBASE_REAUTH_INTERVAL_MINUTES` (or `reauth_interval_minutes`) asks for a
  fresh password before sensitive actions, 1 to 1440 minutes; `0` turns it off.
  See [Re-authentication interval](docs/self-hosting/operations.md#re-authentication-interval).

### Improvement

- A new project's setup list offers `local`, `stag` and `prod` instead of
  `development`, `staging` and `production`, with `prod` protected. Existing
  environments keep their names.
- **Revert** and **Save** sit beside the **Table** and **Editor** switch, and
  the secrets toolbar no longer wraps unevenly on phones.
- Revealing, copying or downloading a secret, revealing an older version, and
  turning on **Show references** show a spinner until the value arrives.
  Before, a slow server looked like a click that did nothing.
- Switches are rounded pills with a round knob, and the off track is lighter
  so it stands out from the row behind it. While **Show references**
  loads, its switch moves to on, outlined, with three dots pulsing in turn.
- While **Editor** loads, it shows the editor's frame with placeholder lines
  shaped like a `.env` file instead of a grey block, so nothing jumps when the
  secrets arrive.
- Update test app rust test coverage up to 95% plus.

### Note

- The password prompt before revealing secrets, minting tokens and backups is
  off by default. Set `DOPBASE_REAUTH_INTERVAL_MINUTES=10` to keep 0.2.2's.
  The CLI still asks for a password on every `export`, `secret get --reveal`,
  `env edit` and `restore`.

### Fixed

- `dopbase server start` stops with exit code 1 when its database file is
  deleted or replaced while it runs. Before, it kept answering with errors.
- **Show references** says why a reference stays as written, such as two
  secrets that refer to each other in a loop, and reveal returns it as
  `unfilled`. Before, every case read "Nothing fills in".
- A version revealed in a secret's **History** no longer shows a
  **Show references** switch, which did nothing there.
- When filling in references fails, the **Show references** switch stays off.
  Before, it looked off but the next click did nothing.
- Loading spinners in buttons and the account menu show at their small size
  instead of 20px.
- `dopbase server start` shuts down cleanly on SIGTERM or Ctrl+C that arrives
  as soon as the port opens. Before, such a signal could kill the server.
- Single sign-on re-authentication now opens in a normal browser tab instead of
  a popup window, reports provider errors back to the dialog immediately while
  keeping **Cancel** usable, and no longer fails on providers that omit
  `auth_time` (such as Google and default Microsoft Entra ID). With those
  providers, a live provider session can confirm without a new sign-in.
- The older-version banner on the 0.1 docs is solid now, so the page no longer
  shows through it as you scroll.
- `dopbase backup` and `dopbase restore` wait up to 15 minutes for a backup to
  download, upload or restore, as the server already does. Before, the CLI gave
  up after 30 seconds and said to check the server's health. A server that
  can't be reached still fails within 10 seconds.
- When the CLI can't reach the server within 10 seconds, it says it could not
  connect, not that the server did not respond within 30 seconds.

### Security

- A personal token made for one environment is recorded under that
  environment's project in the audit log. Before, the record had no project,
  so anyone with `audit.read` saw its name and owner whatever projects they
  could reach. Records written before this release show only to readers of
  the whole log and to the person who made the token.
- Revoking a personal token for a project or an environment is recorded under
  that project too, whether someone revoked it, a new token replaced it, or a
  password change or reset revoked it. Revoke records written before this
  release name no project, so everyone with `audit.read` still sees them.

## 0.2.2 - 2026-11-29

[Dopbase](https://dopbase.com) 0.2.2 adds `dopbase run --command` for shell
strings, and secret references such as `${DB_PASS}`, which stay off until
`DOPBASE_SECRET_REFERENCES=true`. The **Secrets** table can copy key names, and
token names are optional. The server no longer runs in the background and the
**Editor** view is off by default, both listed under **Note**. The database
migrates on first start and 0.2.1 won't open it afterwards, so take a backup
before you upgrade.

### Added

- `dopbase run --command '<command>'` (or `-c`) runs one string in your shell
  with the secrets, so `$API_TOKEN`, `&&` and pipes work, as in
  `dopbase run -c 'npm run migrate && npm start'`. Use single quotes. With no
  terminal, as in CI, systemd or Kubernetes, a stop signal reaches every step
  of the string, not only the shell. See
  [Run a shell command](docs/guide/run-an-application.md#run-a-shell-command).
- The **Secrets** table has a checkbox on each row, and the header box picks
  every key the filter shows. **Copy names** copies just the picked names, one
  per line, ready to paste into a chat with an AI.
- A copy icon next to each key copies its name.
- A secret's value can use another secret from the same environment: write
  `${DB_PASS}` and `dopbase run` fills it in, so a password changed once
  reaches every URL built from it. `${PORT:-5432}` falls back to 5432 when
  `PORT` is missing or empty, and a name that matches no secret stays as text.
  It is off until the server starts with `DOPBASE_SECRET_REFERENCES=true`. See
  [Secret references](docs/guide/secret-references.md).
- `dopbase export` writes the values apps get, and `--raw` writes them as
  stored, with `${KEY}` left in place. **Export** in the web app has a
  **Keep references** box for the same.
- With references on, typing `${` in a value or in the `.env` editor lists the
  keys of the environment, references are coloured, and a name that matches no
  secret gets a note with the closest key. A revealed value that has references
  gets a **Show references** switch; turn it on to see the value apps get.
- Token names are optional. Leave the name empty in the web app, or leave out
  `--name` in the CLI, and Dopbase picks one such as `token-7kq2mx`.
- **Add secret** and **Edit value** have a **Trim whitespace** box, on by
  default. It removes spaces and line breaks at the start and end of a typed
  value when you save and leaves the spaces inside it alone. Untick it to keep
  them.
- `DOPBASE_SECRET_EDITOR` (or `secret_editor` in `server.toml`) turns on the
  **Editor** view of an environment's secrets. While it's off, the page shows
  the table only, with no **Table** and **Editor** switch and no **Paste .env**.
  See [optional features](docs/self-hosting/operations.md#optional-features).

### Improvement

- Hovering a hidden value says a click reveals it for 30 seconds and logs it.
  The countdown on a revealed value now reads **Hide in 28s**, and clicking it
  hides the value.
- `dopbase run` skips a stored secret named `ZDOTDIR` unless `--only` names
  it, because zsh loads code from that folder.
- With no terminal, `dopbase run --mount` sends a stop signal to the command's
  whole process group, so a step that is still running doesn't outlive its
  mounted files.
- A page that takes a moment to load shows a thin bar along the top, and the
  sidebar marks the item you clicked right away. Pages also download in the
  background, so most clicks open at once.
- When a page can't be downloaded, Dopbase reloads once, then says so with
  **Try again** instead of doing nothing.
- **Sign in** keeps spinning until the next page is on screen.
- A long key name in the **Secrets** table ends in "…". Click it to see the
  whole name, the way you click the dots to see a value. Only one opens at a
  time, so revealing a value folds the name back.
- The sign-in, setup and CLI approval pages have a new layout with a link to
  the documentation. Each one ends with where the server runs and its version,
  and **Dopbase** there links to dopbase.com.
- The CLI approval code boxes fill the width of the form.
- Token lists leave out tokens revoked or expired more than 30 days ago, so
  they stay quick however often tokens rotate. The audit log keeps them.
- Hints, warnings, errors and extra fields that appear while you type or
  click now slide open and shut, so the content below moves smoothly. This
  includes the password strength meter on setup, the **Secrets** selection
  bar and revealed values, the `.env` editor's problem list, token expiry
  fields, role settings, and the errors under fields and forms. With reduced
  motion turned on in your system, they appear at once.
- A session records its last use at most once a minute, as tokens do, so
  page loads no longer queue for the database. An idle session can end up to
  a minute early.
- Audit retention removes at most 5,000 records per pass. A larger backlog is
  archived as several files, each with its own `audit.pruned` record.
- Writing a large backup and opening the **Status** page no longer hold up
  other requests.

### Fixed

- A revoked or expired token no longer keeps its name, so a new token can use
  it. An AI agent's replacement token can also take the old token's name.
- The sign-in page no longer jumps when the form appears. The placeholder
  shown while it loads now has the form's shape, and so does the recovery
  key's placeholder on setup.
- A factory reset that couldn't remove its marker file answered `200`, and the
  next restart asked for setup again. It fails, and the server answers `503`
  until `dopbase server setup` finishes the reset.
- Renaming a custom role, or editing its description, removed capabilities
  this version doesn't know.
- Two deletes of the same custom role at once both answered `200` and
  recorded `role.deleted` twice. The second answers `404`.
- Restore during setup can be retried with the same file after a failed try,
  and a backup of the same name already there no longer blocks it.
- Restore during setup records its audit event together with the restore.
  Before, a failed record left the data restored and setup still open.
- Deleting a backup keeps the file when the deletion can't be recorded.
- A secret with a damaged stored nonce answers `500`. Before, the request
  was dropped.
- `--help` for `dopbase import`, `export` and `secret get` matches what they do:
  an import updates existing keys, and a token that reads values isn't prompted.
- Shutdown waits for open requests for `shutdown_grace_seconds` at most, as the
  setting says. Before, one stuck request held the server until it was killed.
- A data directory with `?`, `#` or `%` in its path opened the wrong database
  file.
- `dopbase audit export --output` writes records as they arrive. Before, it
  held the whole export in memory and refused an existing file only at the end.
- `dopbase cache list` and `cache clean` say why a cache could not be read.
- `dopbase env edit` no longer blames an old server for every reply it can't
  read.
- The `.env` editor marked a quoted value with a comment after it, as in
  `A="x" # note` or `A='a' # don't`, or with spaces after it, as an error,
  though it saves fine.
- A wrong password in the **Confirm your password** dialog closed the dialog
  and dropped what you were doing. It now stays open and says the password is
  incorrect. When the server can't be reached or is rate limiting, it says
  that instead of calling the password wrong, and one failed check no longer
  ends the wait for single sign-on.
- A link with `?sso_error=toString`, or an old project link ending in
  `/constructor`, broke the page. Old environment links also keep the `#` part
  of the address now.
- **Edit value** refuses an empty value unless **Use empty value** is ticked,
  as **Add secret** does, and the **Key** hint no longer says `-` is allowed.
- Revoking a token on an AI agent's own page asks first, as the list does. On
  a phone, a filter that matches no agent says so instead of showing nothing.
- A role's real token level shows on its page, and **Write** can be picked.
  Saving a role keeps a token lifetime set outside the editor, such as 7 days,
  and one day reads "1 day".
- The **Users** list stays when a refresh fails, and "Could not reload" on a
  person's or a group's page clears once **Try again** works.
- On the **Audit** page, a chain check that fails replaces the earlier
  "Chain verified" line, and events newer than the last check no longer read
  as verified.
- **Import** shows why **Validate** failed, and asks for a new preview when
  the secrets changed. A file that couldn't open the review no longer stays
  waiting for the next import. The project switcher says when the project list failed
  to load and offers **Try again**.
- The environment and project name errors state the real rule: lowercase
  letters, numbers and single hyphens.
- Before deleting a project or environment, a count that failed to load is
  left out instead of reading as 0.
- **Give access** can pick the same person again after their role failed to
  load.
- Setup accepts a backup named `BACKUP.DOP`, and asks for the setup token
  again when the server refuses the one from the link.
- The upgrade summary after a restore says "1 row" and "1 value", and a file
  just over the size limit no longer reads as the limit itself.
- Exporting without files, and paging through a secret's versions, work in
  browsers older than Safari 17.
- On the **Audit** page, when the next page of events fails to load, the
  message now says so and the events already shown stay.
- **Give access** named two or more protected environments and then said to
  give access to them "on its own". It now says "each one on its own".

### Security

- Changing secrets, environments or projects, and creating a runner token,
  check the caller's access in the same transaction as the write. Before, a
  grant removed at that moment still allowed one write.
- The first sign-in for an unknown email is hashed in the same worker pool as
  every other sign-in.
- Passcode sign-in, single sign-on callbacks, and the caps on sign-ins and CLI
  logins in progress count an IPv6 client per /64, as password sign-in does.

### Note

- **Breaking:** 0.2.2 migrates the database when it starts, and 0.2.1 won't
  start on it afterwards. Take a backup before you upgrade.
- **Breaking:** Dopbase no longer runs the server in the background.
  `server start --background`, `server stop`, `server restart` and
  `server logs` print what to use instead and exit 1. Run `dopbase server start`
  under Docker or systemd. See
  [Removed commands](docs/cli/serve.md#removed-commands).
- **Breaking:** Stop a background server with `dopbase server stop` before you
  upgrade. If you already upgraded, `dopbase server status` shows its PID.
- **Breaking:** `server status --json` has only `status`, `mode` and
  `data_dir`. `client connect` no longer stops a local server, and its JSON has
  no `background_server_stopped`.
- **Breaking:** The **Editor** view is off by default. If your team edits
  secrets as a `.env` file in the web app, set `DOPBASE_SECRET_EDITOR=true`
  before upgrading.

## 0.2.1 - 2026-11-22

[Dopbase](https://dopbase.com) 0.2.1 can store a file such as a `.pem` key as a
secret, and `dopbase run --mount` hands it to a command as a temporary file.
Wrong passwords count per email and client address, and five of them pause
sign-in for 5 minutes. This release also fixes backups, sign-in and several CLI errors.
The database migrates on first start and 0.2.0 won't open it afterwards, so
take a backup before you upgrade.

### Added

- Secrets can hold files such as `.pem` or `.jks`. Upload one in **Add secret**
  or with `dopbase secret set --file`, and get it back with **Download file**
  or `secret get --reveal --output`. Names are saved in lower case with `-`
  for spaces. See [Files](docs/guide/projects-environments-secrets.md#files).
- `dopbase run --mount <KEY>` gives a command a secret as a temporary file, as
  in `dopbase run ops/prod --mount SSH_KEY -- ssh -i {SSH_KEY} host`.
- API: a file secret returns `file` (name, encoding, size), and `PUT` takes
  one. See [File secrets](docs/reference/api.md#file-secrets).
- The 0.1 docs stay online at
  [docs.dopbase.com/v0.1](https://docs.dopbase.com/v0.1/).

### Improvement

- The **Secrets** table shows a revealed value inside its own row, and
  **Updated** reads like `v2 2m` with the full date on hover.
- The **.env** view of the **Secrets** tab is now called **Editor**.
- The **Editor** view and `dopbase env edit` leave file secrets out and keep
  them when you save.
- The **Editor** view and `dopbase env edit` show a value with line breaks
  over several lines inside quotes, and JSON in single quotes. Imports read
  both.
- Five wrong tries pause sign-in for 5 minutes, down from 15. Password
  confirmation, setup tokens and the other rate limits follow.

### Fixed

- **Set a password** kept loading when the sign-in was over ten minutes old.
  It asks you to confirm first.
- **Change password** and **Set a password** say when the session ended or
  there were too many tries. An ended session read as a wrong password.
- Switching environment while the **Editor** view was open left the
  **Secrets** tab blank. It goes back to **Table**.
- The **Editor** view changed a value holding a backslash before `n`, `r` or
  `t`, such as a Google service account key or `C:\new`, when you saved.
- The **Editor** view and the import dialog report a quote that is never
  closed. Before, the quote was saved as part of the value.
- Dropping a file that isn't a `.env` file on an empty environment says so.
  Before, nothing was shown.
- Creating a backup of a database over 250 MB fails with
  `BACKUP_DATABASE_TOO_LARGE`. Before, the backup was written and could never
  be restored.
- A factory reset that couldn't write to the data directory left every route
  answering `503` until a restart. It now fails once and the server keeps
  working.
- The access report and passcode sign-in could time out on a busy server.
  Each held a database connection while it waited for a second one.
- Restoring a damaged 0.1.x backup says the upgrade failed. Before, the
  request crashed.
- `dopbase` says when the server is down or failing. Before, it said the
  credential was invalid or expired, or asked for a password.
- `dopbase export --stdout` piped into a command that stops reading early,
  such as `head`, crashed with exit code 101.
- `dopbase access` showed an audit token as reaching all projects. It reads
  only the audit log.

### Security

- Wrong passwords count per email and client address, so knowing an email no
  longer locks its owner out. All addresses share 50 per email. See
  [Failed attempt limits](docs/reference/security.md#failed-attempt-limits).
- A paused sign-in answers `429` with a `Retry-After` header.
- `GET /api/v1/environments/{id}/secrets/runtime` asks a browser session to
  confirm its password, like reveal and export. `dopbase run` is unchanged.
- Updated `utoipa-swagger-ui` to 10 and `utoipa` to 6, which drops a
  build-only `zip` 3.0.0 with three known CVEs.
- A backup upload checks the caller's role before it reads the file. Before,
  any signed-in account could make the server hold up to 250 MB per request.
- Backup routes other than upload take at most 3 MB, like the rest of the
  API.
- The CLI encodes the names and ids it puts in a request path, and refuses a
  path the server would read differently. A name such as `app#old` could
  reach another project.

### Note

- **Breaking:** 0.2.1 migrates the database when it starts, and 0.2.0 won't
  start on it afterwards. Take a backup before you upgrade.

## 0.2.0 - 2026-11-15

[Dopbase](https://dopbase.com) 0.2.0 adds roles, grants and groups for access
per project or environment, plus personal tokens, AI agents with an owner,
protected environments and a Compare tab. Single sign-on and people management
are off by default, and runner tokens always expire. 0.2.0 won't start on a
0.1.x data directory: back up and restore as described in
[Upgrade to 0.2.0](docs/self-hosting/upgrade-to-0-2.md). The breaking changes
are listed under **Note**.

### Added

- `dopbase restore`, the **Backups** upload and restore during setup take
  0.1.x backups and upgrade them on the way in, with a report of what was left
  out or changed. See [Upgrade to 0.2.0](docs/self-hosting/upgrade-to-0-2.md).
- `dopbase admin passcode <email>`, run on the server machine, prints a
  one-time passcode and a `/launch` link that signs that account in to the
  Admin UI. It lasts 60 seconds (`--ttl`) and works once. API:
  `POST /api/v1/auth/launch`, which answers `401` `PASSCODE_INVALID` for a
  wrong or expired passcode and `429` `RATE_LIMITED` after too many tries.
- `DOPBASE_SSO`, `DOPBASE_RBAC` and `DOPBASE_RBAC_ROLES` (`sso`, `rbac`,
  `rbac_roles` in `server.toml`) turn on single sign-on, people and group
  management, and custom roles. A feature that's off answers `403`
  `FEATURE_DISABLED`.
- `DOPBASE_RBAC_MAX_USERS` (`rbac_max_users`) caps active people while RBAC is
  on. Root, AI agents and disabled accounts don't count. At the limit, adding
  or enabling someone answers `409` `USER_LIMIT_REACHED`.
- Roles and grants. A role holds capabilities and caps the access its grants
  can give; Admin, Member, Auditor and AI agent are built in. A grant gives a
  user or group a level, from `metadata` to `project_manager`, on all
  projects, one project or one environment. `GET /api/v1/auth/session` adds
  `roleName`, `capabilities` and `maxLevel`.
- AI agent capabilities: `agents.view` creates agents and runs your own,
  `agents.view_all` shows every agent, and `agents.manage` changes anyone's.
  Members can create agents, and an agent's owner can give it access up to
  their own. `ownerId` on `POST /api/v1/agents` answers `OWNER_NOT_SETTABLE`.
- **Access** tab on the project page lists who reaches the project, and
  project managers give or remove access there. API: `PUT /api/v1/grants`,
  `DELETE /api/v1/grants/{id}`, `GET /api/v1/projects/{ref}/access` and
  `GET /api/v1/users/{id}/access`.
- **Groups** page. A grant to a group reaches every member, and leaving the
  group takes that access away on the next request.
- Personal tokens (`dpp_`) act as their account from a script or an AI agent,
  limited to a project or environment and a level. Create them on the Account
  page or with `dopbase token personal create`, then use them as
  `DOPBASE_TOKEN`.
- Custom roles on the new **Roles** page or with `POST /api/v1/roles`. Give
  one with `roleId` on `POST` and `PATCH /api/v1/users`.
- Audit tokens: Auditor personal tokens that read the audit log and no project
  data, for a SIEM. Create one with `dopbase token personal create --audit`.
- `dopbase access` shows what you or `DOPBASE_TOKEN` can reach, and
  `dopbase access --project <ref>` lists who reaches a project.
- Protected environments, which a project grant below project manager doesn't
  reach. Turn protection on from Access or with `{"protected": true}` on
  `PATCH /api/v1/environments/{id}` or `POST /api/v1/projects/{ref}/environments`.
- **Compare** tab on the project page shows which keys match, differ or are
  missing across up to four environments, and fills a missing key from
  another environment without showing the value. API:
  `GET /api/v1/environments/{id}/compare`,
  `POST /api/v1/environments/{id}/secrets/{key}/copy`, and `"createOnly": true`
  on `PUT /api/v1/environments/{id}/secrets/{key}` to refuse a key that exists.
- Guided setup: a checklist on Projects until the first project exists, a
  development, staging and protected production list for an empty project, and
  copy or `.env` import for an empty environment
  (`POST /api/v1/environments/{id}/copy-secrets`).
- Environment IDs in the console. Click one to copy it, then use it in place
  of `project/environment`, as in `dopbase run env_918204 -- npm start`.
- **Activity** tab with the audit trail for an environment or its project,
  linking to the full audit log with the same filters.
- **Settings** tab where project managers rename the project and protect,
  rename or delete its environments.
- **AI agents** page for token-only accounts used by bots and CI, with an
  owner, **New token** and **Transfer owner**, which revokes the agent's
  tokens. API: `"replaceExisting": true` on `POST /api/v1/agents/{id}/tokens`.
- A page for each person and each group, with tabs for their access, groups
  or members, and tokens. Access shows where every grant comes from.
- Disable an account without deleting it: it is signed out and its tokens
  stop. API: `POST /api/v1/users/{id}/disable` and `/enable`.
- Setup has root save a recovery kit with the master key before the console
  opens.
- The CLI approval page shows the machine, client, address and expiry before
  you approve, and **It doesn't match** denies the request. **Go back** on the
  code, denied, expired and signed-in screens opens Projects.
- A wrong password says how many tries are left before a 15-minute pause.
- The audit log opens an event in a side panel that shows whether the hash
  chain checks out up to it. **Verify chain** checks the whole log.
- **Forgot password?** on the sign-in page says who can reset it.
- `GET /api/v1/users/identities` returns only each account's `id` and
  `email`.
- Health checks on the Status page and `GET /api/v1/status`, with a fix button
  for each failing one, **Run checks**, **Copy diagnostics** and a **Disk
  usage** card. `POST /api/v1/status/checks/run` runs them now.
- `update_check` in `server.toml` (or `DOPBASE_UPDATE_CHECK=true`) lets the
  Status page say when a newer release is out. It is off by default.
- `GET /api/v1/runtime/secrets` gives a runner token the secrets of its own
  environment, so an SDK needs only the server URL and the token. It supports
  `ETag` and `If-None-Match`.
- The CLI sends `User-Agent: dopbase/<version>`, and every API response
  carries `X-Dopbase-Version`. When the server is a minor or major release
  ahead, the CLI prints one warning per command. Set
  `DOPBASE_VERSION_WARNING=false` to hide it.
- A request whose `User-Agent` names a Dopbase CLI older than 0.2.0 gets `400`
  `CLI_UPGRADE_REQUIRED` with the command to update. No released CLI sends
  one: 0.1.x CLIs send no `User-Agent`, so they aren't refused, and
  `GET /api/v1/health` answers every client.

### Improvement

- Service accounts are now AI agents owned by root with the same reach, and
  their `dpa_` tokens keep working. The built-in AI agent role reaches up to
  Write, and new agent tokens start on Read.
- Lists show only the projects and environments your grants reach, and the
  rest return 404. The upgrade gives admins `project_manager` and members
  `write` on all projects; new members start with no access.
- Creating a project needs `projects.create`, and the creator becomes its
  project manager.
- Nobody can change an account above their own, give a role they don't hold,
  or change their own grants.
- The audit log shows each reader what their role allows. Auditor and root
  see every event; members see their own actions and nothing from
  environments they can't reach.
- A personal token that reaches values can reveal, export and run without a
  password prompt.
- `dopbase run` with a runner token runs the token's environment and needs no
  reference. A reference or `DOPBASE_ENV` naming another environment stops the
  run.
- `dopbase client status` shows the account's role and how the CLI signed in.
  The JSON output adds `role`.
- `dopbase server start` opens with `Dopbase <version>` and one line under
  it, instead of the name, tagline and version on three lines.
- Single sign-on tells a disabled account that it is disabled. Before, it
  said no account used that email. The login redirect and the
  `sso_login.failed` audit event carry `account_disabled`.
- `dopbase client connect local` no longer needs the local server running, and
  follows the instance's public URL. See
  [client connect](docs/cli/connect.md#return-to-the-local-server).
- `dopbase admin reset-password` works with the server running or stopped,
  and prints the data directory it changed.
- Timestamps in API responses look like `2026-11-08T09:30:00.000Z`, with
  milliseconds and `Z` instead of `+00:00`.
- `GET /api/v1/status` returns `null` for a count it couldn't read instead of
  failing. `GET /api/v1/instance` can report `keyAvailability` as `changed`,
  `missing` or `unreadable`.
- Uploading and restoring a backup get 15 minutes before they time out,
  instead of 30 seconds.
- CLI commands against an `http://` server start about 100 ms faster on macOS.
- A runner token's `last_used_at` is written at most once a minute.
- **Projects** is a tree: each project opens to list its environments.
- Environment pages use names, as in `/projects/payments/prod/secrets`. Old
  ID links redirect, and renaming an environment breaks links to its old name.
- The project page has a context bar with project and environment switchers
  (press E) and **Run**, which shows how to run an app with its values.
- The **Secrets** table has a key filter, a .env view and a row menu. **Copy
  value** copies without showing the value and is audited like a reveal.
- The sidebar groups pages under Workspace, Access and Instance, and a page
  your role can't open shows **No access**.
- Sign in, Setup and CLI approval have a new layout. Sign in puts single
  sign-on first and warns when Caps Lock is on.
- **Backups** puts each backup's actions in a row menu, and deleting one asks
  for its file name.
- **Audit log** filters are chips kept in the address.
- The Admin UI caches what it has read, so going back to a screen is instant.
- The project page works on phones.
- New Dopbase logo and icon set in the console, docs and README.
- The security policy now lists supported versions: 0.2.x gets security
  fixes, and 0.1.x and earlier don't.
- The README explains how secrets are encrypted and stored, and what Dopbase
  can't protect against.
- The project rail is gone. Use the Projects tree instead.
- The `/instance` page redirects to `/status`.

### Security

- Wrong passwords sent all at once can't get past the 5-try limit. The same
  holds for password confirmation, factory reset, CLI login codes, single
  sign-on callbacks and the setup token.
- Wrong setup tokens count per client address, 5 in 15 minutes, with 50
  shared by everyone, so one caller can't keep setup closed.
- Runner tokens stop while the person who made them is turned off, and go
  when they're deleted. Creating one needs a recent sign-in.
- A new password, set by the account or by an admin, revokes the account's
  personal tokens as well as its sessions.
- Downloading the master key and restoring a backup need a recent sign-in from
  CLI sessions as well as browser ones.
- Linking a single sign-on identity needs a recent sign-in.
- `PUT` on a secret and a merge import respect the 1,000-key and 2 MiB limits
  per environment.
- Restoring a backup keeps tokens revoked since the backup was made revoked.
- `dopbase run` skips `GIT_CONFIG_*`, `GIT_SSH_COMMAND`, `PAGER`, `EDITOR`,
  `PYTHONPATH` and similar names unless `--only` names them. See
  [names that load code](docs/guide/run-an-application.md#names-that-load-code).
- Creating, downloading, uploading or deleting a backup, and downloading the
  master key, fail when the audit record can't be written.
- A runner token gets the same 403 for an environment that doesn't exist as
  for one it can't reach.
- `dopbase run` with a runner token prints only the key count and source, and
  leaves out the project, environment and ID.
- A runner token's 403 repeats the reference only when it has no control
  characters, so a crafted reference can't fake lines in a CI log.
- A failed backup re-key returns a generic message; the cause, which could
  name environment IDs and secret keys, goes to the server log.
- The CLI no longer prints the password of a server address it rejects.
- `dopbase logout` ends the CLI session on the server before deleting the
  saved login, so a copied session token stops working.
- The CLI and single sign-on use rustls 0.23.46 and rustls-webpki 0.103.16.
  They fix four TLS advisories (CVE-2026-123609, CVE-2026-123610,
  CVE-2026-123611, CVE-2026-123613) and reject certificates issued through the
  distrusted emSign intermediates (CVE-2026-111943).
- Backups are read and written with zip 9.5, which fixes CVE-2026-115905,
  CVE-2026-115906 and CVE-2026-115909. Dopbase never called the affected code.

### Note

- **Breaking:** 0.2.0 stores its data in a new schema and won't start on a
  0.1.x data directory. Back up on 0.1.x, then run `dopbase restore` on a fresh
  0.2.0. Everyone signs in again afterwards.
- **Breaking:** Single sign-on and people management are off by default. If
  you use them, set `DOPBASE_SSO=true` and `DOPBASE_RBAC=true` before
  upgrading, or accounts that only sign in with single sign-on are locked out.
- **Breaking:** Audit records are kept for 365 days by default. A
  `server.toml` with no `audit_retention_days` line starts archiving older
  records to `audit-archive/` after the upgrade; set it to `0` to keep all.
- **Breaking:** Backups are written as `DOPBASE_BACKUP_V3`, which 0.1.x can't
  restore.
- **Breaking:** Restore during setup needs the setup token before the file and
  master key, in `X-Dopbase-Setup-Token` or as the first form field. Otherwise
  it answers `400` `SETUP_TOKEN_REQUIRED`; oversized fields answer
  `MULTIPART_FIELD_TOO_LARGE`.
- **Breaking:** Runner tokens always expire: 90 days by default, a year at
  most, and new ones pick a lifetime. `--expires-in never` answers
  `EXPIRY_INVALID`. Runner tokens restored from 0.1.x expire within 365 days.
- **Breaking:** New runner token names must start with a lowercase letter, use
  only lowercase letters, numbers and single hyphens, and be at most 63
  characters; others get `TOKEN_NAME_INVALID`. Existing tokens keep theirs.
- **Breaking:** `/api/v1/users` lists and changes people only. AI agents live
  under `/api/v1/agents`, have a `name` instead of an `email`, and new ones get
  an `agt_` id. See [identity](docs/reference/identity.md).
- **Breaking:** Refused admin requests say `Your role does not allow this operation.`
  instead of `This operation requires an administrator.`
- **Breaking:** `PATCH /api/v1/environments/{id}` returns
  `ENVIRONMENT_UPDATED` instead of `ENVIRONMENT_RENAMED`.
- **Breaking:** `dopbase login` and `dopbase logout` exit with code 1 while
  `DOPBASE_TOKEN` is set, since the token wins over a saved login. Drop
  `dopbase logout` from CI cleanup that runs with the token set.
- **Breaking:** `/api/v1/service-accounts` is removed. Use
  `POST /api/v1/agents` and `/api/v1/agents/{id}/tokens`.
- **Breaking:** `GET /api/v1/status` no longer returns `databaseHealth` and
  `keyAvailability`. They were always `healthy` and `available`.
- Restoring 0.1.x backups is deprecated and planned to go away in 0.3.0.
  Upgrade 0.1.x instances to 0.2.x first; there will be no direct path from
  0.1.x to 0.3.0.

### Fixed

- `dopbase client connect local` works while `dopbase server start` runs in
  the foreground. See [client connect](docs/cli/connect.md).
- `dopbase admin reset-password` and `dopbase admin factory-reset` refuse
  while the CLI is connected to a different server, instead of changing the
  local instance.
- `dopbase admin reset-password` no longer creates a data directory, database
  or master key where there is no instance, and no longer upgrades the database.
- Restoring a backup keeps the restoring account's last sign-in time.
- `dopbase server logs --watch` exits 0 on Ctrl+C even when you press it
  right as the command starts. Before, an early Ctrl+C ended it with exit 130.

## 0.1.10 - 2026-10-26

[Dopbase](https://dopbase.com) 0.1.10 adds single sign-on for the Admin UI
through OpenID Connect, browser approval for `dopbase login`, and secret
version history with rollback. The audit log becomes a hash chain that
`dopbase audit verify` checks, and it can be listed, exported, and pruned on a
schedule. The Admin UI works on phones. Migrations now use timestamp versions,
so a database cannot go back to 0.1.9, and the invalid email error code is
now `EMAIL_INVALID`.

### Added

- Accounts can go without a password once single sign-on is on. Administrators
  leave the password empty on the Users page, which marks such accounts, and
  the person signs in through the provider and can set a password later on the
  Account page. Root can turn on **Require single sign-on**, which refuses
  password sign-in for everyone except root, so root stays the way back in.
  Turning single sign-on off lifts it, and the settings page warns how many
  accounts have no password before you turn it off or remove it. Sensitive
  actions can be confirmed at the provider in a popup that asks for a fresh
  sign-in (`max_age=0`) and checks `auth_time`; in the CLI, an account that
  cannot use a password, because it has none or single sign-on is required,
  approves a code in the Admin UI instead of typing one, and only the owner of
  that terminal session can approve it. Administrators can unlink an account's
  identity, and people with a password can unlink their own. Root can also
  hide the password form so the sign-in page shows only the single sign-on
  button; passwords keep working in the CLI and the API, and root reaches the
  form at `/login?password`. In the API, `POST /api/v1/users` accepts no `password` while single sign-on
  is on, users report `hasPassword` and `ssoLinked`, and
  `GET /api/v1/auth/session` reports `hasPassword`, `passwordConfirmation`,
  and `ssoConfirmation`. New audit events: `sso_identity.unlinked` and
  `sso_provider.policy_changed`. Issue #121.

- Single sign-on for the Admin UI through one OpenID Connect provider, with
  presets for Google, Microsoft Entra ID, Okta, Auth0, Amazon Cognito, Clerk,
  Supabase, and Keycloak, plus an option for any other OpenID Connect
  provider, such as Authentik or Zitadel. The presets live in one file,
  `app/src/modules/sso/presets.toml`, so adding a provider takes one new entry
  and no database or Admin UI change; `CONTRIBUTING.md` lists the fields.
  `GET /api/v1/sso/provider` returns the list as `presets`, and saving an
  unknown preset fails with `SSO_PRESET_INVALID`. It needs an HTTPS public
  URL (`localhost` excepted): the settings page stays locked and says how to set one until then, and the
  server refuses setup and sign-ins without it. Issuers entered with or
  without a trailing slash are stored the way the provider publishes them.
  Root configures it on the new Single sign-on page, registers the redirect URI it shows, and
  must complete a test sign-in, which links the root account, before turning it
  on. The sign-in page then shows a **Sign in with …** button. A first sign-in
  links to an existing admin or member account only when the provider marks
  the email as verified; later sign-ins match the provider's subject
  identifier, so an email change at the provider cannot move the identity. Root
  is never linked by email, unknown emails are refused, and people can link
  from the Account page by hand. Saving a different issuer, for example when
  moving from Google to Keycloak, removes the old links and turns single
  sign-on off until the next test sign-in; people then link again by verified
  email. Entra accounts link by email only with the
  `xms_edov` claim. Sign-ins use PKCE, a nonce, and a `state` bound to the
  starting browser, and finish through a one-time handoff code, so the
  session cookie and CSRF token are set the same way as for password login.
  The client secret is encrypted with the master key, re-encrypted on key
  rotation, and restored with backups. Passwords keep working. New audit
  events: `sso_provider.*`, `sso_identity.linked`, and `sso_login.failed`;
  logins record `method: sso`. Issue #121.

- `dopbase login --browser` signs the CLI in through the Admin UI, so the
  password is never typed in the terminal. It prints a link to copy into any
  browser and a short code, then waits until the code is approved at
  `/cli/approve`. `--browser-open` also opens the link in this machine's
  browser, and `--password` forces the password prompt. The approval page
  stands on its own, with the code entered in one box per character. It uses
  the browser's current session and shows which account it will sign in, with
  a button to switch. Approving needs a recent confirmation, so an older
  session gets the usual confirm dialog instead of being signed out. With no
  session, or one that ends while the page is open, it goes to the sign-in page
  and back, without the "session expired" dialog. Plain
  `dopbase login` keeps asking for a password and switches to the browser when
  the server reports that single sign-on is on or password login is off. The
  new `GET /api/v1/auth/methods` endpoint reports which methods a server
  accepts. The approval page shows the requesting hostname and IP address.
  After an approval it counts down for 5 seconds and closes the tab. If the
  browser won't let it, because the tab wasn't opened by a script, the page
  says it can be closed by hand.
  Approvals and
  denials are audited as `cli_login.approved` and `cli_login.denied`, and the
  issued session as `login.succeeded` with `method: browser`. Codes expire
  after 10 minutes and work once, wrong codes are rate limited per session,
  and Ctrl+C cancels the pending request. Issue #30.

- `dopbase run` can pick which secrets reach the child. `--only KEY[,KEY]`
  injects only the named keys and stops before the child starts if one is not
  stored; `--allow-missing` turns that into a warning.
  `--preserve-env KEY[,KEY]` keeps the value the shell already has for the
  named keys. Both flags repeat and take comma lists. Warnings and the summary
  line go to standard error and contain names only. Issue #17.

- Secrets keep their version history. Every save (set, import, project init,
  or rollback) stores the new version encrypted, with the change type, who
  made it, and when. `dopbase secret history <ENVIRONMENT_REF> <KEY>` lists
  versions newest first with their status (`current`, `available`, or
  `expired`), pages with `--limit` and `--before`, prints the next-page
  command to standard error, and prints the API page unchanged with `--json`.
  `dopbase secret get <ENVIRONMENT_REF> <KEY> --version <N>` shows one
  version, and `--reveal` prints its value after password confirmation. The
  history never contains values; reveals are audited as
  `secret.version_revealed`. Issue #33.

- `dopbase secret rollback <ENVIRONMENT_REF> <KEY> [VERSION]` saves the value
  of an earlier version as a new version and leaves the history unchanged, so
  a rollback can be rolled back too. Without VERSION it lets you pick from the
  versions that can still be restored. It shows the current version, the one
  being restored, and the resulting version number, then asks for
  confirmation unless `--yes` is passed; without a terminal, VERSION and
  `--yes` are required. The request carries the version you saw, so a
  rollback is refused with `SECRET_VERSION_CONFLICT` if someone changed the
  secret in the meantime. Rollbacks are audited as `secret.rolled_back` with
  the source, previous, and new versions and no value.

- The secrets table in the web UI has a History button on each row, and the
  update dialog links to it. The History dialog lists versions, reveals an
  earlier value for thirty seconds after a password check, and rolls back
  after one confirmation. When the secret changed while the dialog was open,
  it reloads the history and asks you to try again.

- `GET /api/v1/environments/{id}/secrets/{key}/versions`,
  `POST .../versions/{version}/reveal`, and `POST .../rollback` serve the same
  features to scripts. Listing has the access of `secret list`; reveal and
  rollback need a project manager, the CSRF header and recent password
  confirmation for browser sessions, and refuse runner and AI agent tokens.

- `secret_history_versions` in `server.toml`, or
  `DOPBASE_SECRET_HISTORY_VERSIONS`, sets how many of the newest versions of
  each secret keep their value (2 to 1000, default 20). New instances start
  with `secret_history_versions = 20` in the generated `server.toml`. Older
  versions keep their metadata and show as `expired`. Pruning happens when a secret is
  saved, so a lower count applies to each secret on its next save. The
  `20261024010048_secret_versions` migration adds the `secret_versions` table
  and records every existing secret as
  its first version. Backups, restores, and master key rekeying carry the
  retained versions.

- The audit log is now a hash chain. Every audit record stores its position,
  the hash of the record before it, and the hash of its own contents, so a
  record that was modified, removed, or inserted after the fact stands out at
  that point in the chain. `dopbase audit verify` recomputes every hash in
  sequence order, stops at the first break, and exits with code `0` when the
  chain is intact and `2` when it is broken. It prints the head sequence and
  hash for external anchoring, and `--json` prints the full report.
  `GET /api/v1/audit-events/verify` serves the same check to scripts and is
  restricted to administrators, like the audit log itself.

  Records written before this release are never sealed after the fact:
  verification reports them as `legacy` without failing, and any record
  without a chain position that is newer than the chain fails verification.
  The database rejects updates of sealed records. The chain columns are
  additive: existing audit endpoints, filters, and clients keep their shape,
  and verification reads no secret values. Contributed by bosd in #123.
  Issue #119.

- `dopbase audit verify --anchor SEQ:HASH`, or `anchorSeq` and `anchorHash`
  on the verify endpoint, compares the log with a head saved outside the
  server and reports `matched`, `mismatch`, `missing`, or `pruned`. This
  catches what the chain alone cannot: a fully rewritten log, or deleted
  newest records. The server also logs the head as an `audit checkpoint` at
  startup, at shutdown, and after every verification.

- `dopbase audit list` shows one page of audit events, newest first, as a
  table of time, chain sequence, actor, action, resource, project, and
  environment. It takes the same `--action`, `--project`, `--environment`,
  and `--actor` filters as `dopbase audit export`, plus `--limit` (1 to 200,
  default 50) and `--cursor`. When more events match, the command for the
  next page is printed to standard error with the same filters, and `--json`
  prints the API page unchanged. Stored control characters show as `?` in
  the table, so a planted record cannot rewrite the terminal around it.
  Administrators only; no secret values are read.

- `dopbase audit export` streams audit records as JSON lines to standard
  output or, with `--output <FILE>`, to a file written with owner-only
  permissions that is never replaced without `--force`. `--action`,
  `--project`, `--environment`, and `--actor` narrow the stream, and `--limit`
  caps it; without filters every record is exported by following pagination to
  the end. Each line is the record exactly as the audit list API returns it,
  chain fields (`seq`, `prevHash`, `recordHash`) included, so any exported
  record can serve as a verification anchor. Export requires an
  administrator account and reads no secret values. Contributed by bosd in
  #124. Issue #119.

- `audit_retention_days` in `server.toml`, or `DOPBASE_AUDIT_RETENTION_DAYS`,
  sets how many days audit records are kept; unset keeps them forever. New
  instances start with `audit_retention_days = 365` in the generated
  `server.toml`. Existing instances keep their whole log until you add the
  setting. Older records are archived as JSON lines to `audit-archive/` in
  the data directory before they are deleted, and an `audit.pruned` record
  marks where the chain continues, so `dopbase audit verify` still passes.
  Retention runs at startup and then once a day, never inside the request
  that writes a record.
  Back up `audit-archive/` separately: snapshots store the database only.
  Contributed by bosd in #125. Issue #119.

- A Sign in with Google tutorial, with a diagram of the sign-in flow, that
  covers the Google Auth Platform setup, the OAuth client, the Dopbase
  settings, and the errors people run into most, such as
  `redirect_uri_mismatch`.

- A Sign in with Keycloak tutorial, with screenshots, that runs Keycloak in
  Docker next to a local Dopbase and walks from creating the realm and client
  to a member signing in. It is tested with Keycloak 26.4.7 and ends with
  what changes for production and the common errors.

- Screenshots in the documentation open full size when clicked. Escape, the
  Close button, or a click on the image closes the view.

### Improvement

- The SQL for single sign-on, sign-in, CLI login, and users now lives in each
  module's `repository.rs`, with the services calling it, as in the other
  modules. Behavior is unchanged.

- Code that hard-codes one of the four fixed roles (root, admin, member,
  ai_agent) is marked with a `TODO(rbac):` comment, so the role-based access
  control work can find every place with `rg "TODO\(rbac\)"`.
  `CONTRIBUTING.md` and `CONTEXT.md` explain the marker.

- Adding a migration file now rebuilds the binary. `sqlx::migrate!` embeds the
  migrations at compile time, and without a build script a new file was only
  picked up after some Rust source changed, so local builds and tests could run
  a stale set.

- Pull request descriptions have a Demo section. Features and improvements
  need a screenshot or video, and other changes write `Not needed:` with a
  reason. The template check enforces it, and `CONTRIBUTING.md` explains what
  counts.

- The update dialog in the web UI shows the key as a read-only field with
  the current version, and says which version the save creates.

- Audit records store the client's IP address, which was always empty
  before. Behind a reverse proxy, list it in `trusted_proxies` in
  `server.toml` or `DOPBASE_TRUSTED_PROXIES`, and the address comes from
  `X-Forwarded-For` for that proxy's connections only, so a client cannot
  choose the address it is recorded under. The audit list API returns
  `ipAddress`, and the Audit page shows it with the actor type when an
  event is expanded.

- Restoring a backup archives the current audit log to
  `audit-archive/pre-restore-<TIME>.jsonl` before replacing it, so records
  written after the snapshot are kept; the restore stops if the archive
  cannot be written. `backup.restored` names the archive, its record count,
  and the replaced chain's head.

- The admin UI now works on phones and tablets. Below 1024px the sidebar
  folds into a top bar with a menu button that opens the navigation in a
  side sheet, and the project rail moves behind a `project / environment`
  switcher at the top of the Projects page.
  Tables for secrets, tokens, backups, and audit events keep their
  key columns on small screens and show the rest as a second line under each row.
  Dialogs dock to the bottom of a phone screen and scroll inside,
  so their buttons stay in reach. Project and environment rename and delete
  buttons are always visible on touch screens, and form fields use
  16px text on phones so iOS no longer zooms in when a field is focused.

### Security

- Improved security to prevent secret value guessing when importing secrets
  in the Admin UI. The import also checks whether the session has expired.
  Reported by kta1kri.

- Fixed an account lockout bypass where failed logins for fake emails could
  reset the attempt budget. The limiter now keeps locked entries, evicts the
  keys with the fewest failures first, and scans for evictions in batches.
  Applies to password confirmation, setup, CLI login codes, and SSO callbacks.
  Reported by onurcangnc.

- A failed login now takes as long for an unknown email, or an account with
  no password, as for a wrong password: Dopbase verifies against a dummy hash.
  Before, an unknown email answered at once, which told an attacker which
  emails have accounts.

- Turning on **Require single sign-on** signs out every account except root,
  so sessions started with a password, CLI ones included, do not outlive the
  policy.

- One client can hold at most 20 pending single sign-on sign-ins and 20
  pending CLI login requests, so the anonymous endpoints cannot be used to
  fill the global caps and block everyone else.

- Redirect targets after sign-in refuse backslashes and control characters,
  which browsers can turn into a path to another site.

### Note

- **Breaking:** The error code for an invalid email is now `EMAIL_INVALID`. It
  was spelled `EMAIL_INVAILD`; API clients that match on it need the new
  spelling.

- **Breaking:** Database migrations use UTC timestamp versions
  (`YYYYMMDDHHMMSS_<name>.up.sql` and `.down.sql`), the format
  `sqlx migrate add -r` generates, so two branches no longer pick the same
  four-digit number. The existing migrations kept their names and only gained
  the timestamp; 0.1.9 databases move onto the new versions automatically at
  startup, and downgrading to 0.1.9 after this release is not supported.
  Contributed by meulatea in #140. Issue #139.

- **Breaking:** `dopbase run` no longer injects reserved names from stored
  secrets, and prints the skipped names to standard error. The list covers the Dopbase
  control variables (`DOPBASE_TOKEN`, `DOPBASE_URL`, `DOPBASE_ENV`,
  `DOPBASE_DATA_DIR`, `DOPBASE_SECRETS_PATH`) and the shell variables skip:
  `PATH`, `HOME`, `PS1`, `PS2`, and names that start
  with `XDG_` or `LC_`. Before, a stored `DOPBASE_TOKEN` was injected even
  though the inherited one was removed.
  Names that load code into the child (`LD_PRELOAD`, `LD_LIBRARY_PATH`,
  `DYLD_INSERT_LIBRARIES`, `DYLD_LIBRARY_PATH`, `NODE_OPTIONS`, `PERL5OPT`,
  `PYTHONWARNINGS`, `BASH_ENV`, `PROMPT_COMMAND`, `JAVA_TOOL_OPTIONS`,
  `PHPRC`) are skipped too unless `--only` names them; then they are
  injected with a warning. If you store `NODE_OPTIONS` or another of these on
  purpose, add it to `--only`. `NODE_VERSION`, `BROWSER`, `HOSTNAME`,
  `WINDIR`, and `USERPROFILE` are still injected, with a warning. The summary
  line counts injected keys, as `N of M key(s)` when some were left out.

- Deleting a secret, an environment, or a project also deletes the version
  history of the secrets involved, and so does a replace import for the keys
  it removes. Restoring deleted secrets is tracked in #135.

- The unused `user_agent` column is removed from `audit_events`; nothing
  ever recorded a value in it.

- Audit records name the root user's actions with the actor type `root`
  instead of `admin`, so they stand apart from other administrators. Other
  administrators keep `admin`.

### Fixed

- `GET /api/v1/auth/session` returns a `csrfToken` for browser sessions. Before,
  only the tab that signed in had a token, so an Admin UI tab opened from a
  link or in a new window could read but not change anything. The new token is
  derived from the session's own on the server, and both stay valid.

- Dialogs in the web UI stack in a fixed order: page dialogs, then the
  password confirmation, then "Session expired". Before, a dialog could
  open behind the one that was already up. When the session expires, every
  other dialog closes, so saving with an expired session leaves only
  "Session expired" and its sign-in button on screen, without an error
  banner behind it.

- The "confirm your password" dialog clears the password field whenever it
  closes. Before, a password typed and then cancelled was still filled in the
  next time the dialog opened.

## 0.1.9 - 2026-10-07

[Dopbase](https://dopbase.com) 0.1.9 adds guided server setup, optional web UI,
background server management, terminal secret editing, and runner exports for
pipelines. AI agent tokens can read CLI metadata. Run token arguments, legacy
server commands, and some setup responses change in this release.

### Added

- Runner tokens can export their assigned environment with `dopbase export`,
  using `DOPBASE_TOKEN` or an encrypted credential saved by `login --token`.
  Pipeline exports need no terminal or password prompt and require a live server
  response. Export formats, private files, and overwrite protection remain
  unchanged. Added an AWS CodeBuild example using Secrets Manager.

- `dopbase env edit <ENVIRONMENT_REF>` opens an environment in Vim, Neovim,
  Helix, nano, or a custom terminal editor. It checks the target before password
  confirmation and offers to add secrets when an environment is empty. It
  validates edits, previews key changes, removes editor files, and saves only
  after confirmation. Prints "Checking changes..." and "Saving..." while
  waiting for the server.
  Comments and ordering persist across CLI and UI sessions. `--editor` selects
  a command and `--dry-run` previews without saving. Protected editor profiles,
  private files, revision checks, and session cleanup reduce plaintext exposure.
  Custom commands require acknowledgement; comments remain unencrypted metadata.

- Disable the web UI with `web_ui = false` in `server.toml`,
  `DOPBASE_WEB_UI=false`, or `server start --no-web-ui`. It stays enabled by
  default. CLI and REST API access remain available, and API documentation uses
  its own setting. Background restart preserves launch overrides.
  `server setup --web` explicitly enables the UI for that run without changing
  saved configuration.

- `DOPBASE_ROOT_EMAIL` supplies the root email for `server setup`, with explicit
  `--email` taking precedence. CLI setup generates a password without prompts;
  web setup includes the email in its link and prefills the editable form.
  `server setup --web --email` is now supported. Invalid email defaults fail
  before setup writes files. On fresh `server start`, the variable creates root
  with a generated password shown once; initialized startup ignores it.

- `dopbase server setup` initializes a local instance through guided root-account
  prompts or `--email` with a generated password shown once. `--json` supports
  generated-password setup. `server setup --web` runs the existing web claim
  and backup-restoration flow.

- `dopbase server start --background` (or `-b`) starts a managed background
  server. `server restart` restarts it with the saved CLI and server environment
  overrides while rereading configuration.

- Server startup now creates missing server and client configuration files with
  commented examples for every supported setting. Client saves include the
  reference above active settings.

- Community discussion forms, starter tutorials with verified CLI output, and
  links from the README, documentation, and issue chooser.
- A discussion publication manifest and a maintainer checklist for categories,
  pins, and the first month of community follow-up.

### Improvement

- Linux and macOS release downloads use tar.gz archives with gzip level 9.
  Release steps run through tested Bash scripts, cache dependencies, and support
  a manual build run without publishing. Releases stay drafts until uploads are
  verified; reruns preserve published assets.

- The public shell installer shows download progress, verifies SHA-256, and
  checks the new binary with `--version` before replacing an existing install.
  It reports the installed path and current server commands. It requires
  tar/gzip and supports tar.gz releases only.

- `dopbase env list` and the list printed after `env clone` show a single
  `ENVIRONMENT` column with `project/environment` values. IDs, update times,
  and JSON output keep their existing format.

- CLI tests now cover every public command and subcommand, with shared fixtures
  for real server and terminal workflows. Removed repeated cases and duplicate
  backend test runs.

- `server start` initializes fresh instances automatically through the existing
  protected web setup flow or a root email with generated credentials. Foreground
  and background modes keep serving after setup. Background credentials return
  only to the launching command, including an optional `setup` object in JSON.
  Disabled UI settings are respected; interrupted factory resets still require
  explicit setup. Credential-output failure stops the new server and preserves
  the initialized account for offline password recovery.

### Security

- Runner exports enforce environment scope and record the runner token ID and
  secret count in the audit log without secret values. Human password
  confirmation, browser CSRF checks, and AI agent restrictions remain in place.

### Note

- **Breaking:** Removed `dopbase run -t <TOKEN>` and `--token <TOKEN>`.
  Inject `DOPBASE_TOKEN` through a CI secret store or deployment platform, or
  save a runner credential with `dopbase login --token`. Authentication now
  resolves `DOPBASE_TOKEN`, then the encrypted saved credential. An invalid
  environment credential never falls back to saved credentials. Arguments
  after `--` still belong to the child command.

- **Breaking:** With the web UI disabled and no bootstrap root email, background
  startup with `--json` writes
  `success = false` and `info.code = "SETUP_REQUIRED"` to stdout, replacing
  `error.SETUP_REQUIRED` on stderr. The notice includes `message`, `data_dir`,
  and `config_file`. Update scripts that read the previous response.

- Existing initialized installations preserve accounts and credentials. No
  database migration is required. Explicit terminal setup, web setup, and backup
  restoration keep their existing behavior. `dopbase init` retains its project
  and environment workflow.

- **Breaking:** `dopbase server up` and `dopbase server down` have been replaced by
  `server start --background` or `server start -b` and `server stop`.
  The old commands show an informational migration notice and exit with
  status 1 without changing server state. JSON mode returns `COMMAND_REPLACED`
  information on stdout. Servers started before this change need one manual
  stop/start before restart is available. Update scripts that use the previous commands.

### Fixed

- AI agent tokens now work with `project list`, `project show`, `env list`,
  `env show`, `secret list`, and `secret get` without `--reveal`. Metadata reads
  validate the token through the API instead of requiring a human session.
  Invalid, expired, and revoked tokens fail without falling back to saved
  credentials. Secret values and writes remain restricted.

- CLI documentation now lists the `env edit` fallback order correctly:
  `nvim`, `vim`, `hx`, then `nano`.

- Secret exports include values, layout, and a revision from one snapshot.
  Imports check supplied revisions during dry runs as well as apply, protecting
  edits from concurrent changes. Layout imports reject slots containing values.
  CLI response buffers are cleared after parsing, and exported JSON values are
  moved out of the response instead of copied.

- Background startup shows the short `dopbase server stop` and
  `dopbase server restart` commands. JSON output includes both
  `stop_command` and `restart_command`.

- Direct invocation of the internal supervised server mode no longer claims a
  runtime-owned file descriptor. Readiness reporting attaches only to an
  inherited write pipe, preventing reactor failures during startup rejection.

- Remote CLI exports now send an explicit content length for empty POST
  requests, avoiding HTML errors from hosts that require it. The fix also
  applies to other CLI commands that send empty POST requests.
- CLI errors now report the HTTP status when a server returns a non-JSON error
  response.

## 0.1.8 - 2026-09-26

[Dopbase](https://dopbase.com) 0.1.8 adds configurable expiry for runner and AI agent tokens and a CLI
command to clone an environment's secrets. Interactive `dopbase run` commands
now keep terminal input, and the Admin UI shows token expiry and clearer audit
details.

### Added

- Runner and AI agent tokens can now expire after a chosen number of hours or
  days, up to three years, or have no expiry. The Admin UI offers preset and
  custom durations; `dopbase token create` accepts `--expires-in`.
- `dopbase env clone PROJECT/ENVIRONMENT NEW_NAME` creates an environment in
  the same project and copies its current secrets without a temporary file.

### Improvement

- Secrets table rows now brighten on hover, and expanded audit events show their raw timestamp.
- Grouped the Users page controller's values and functions into `state` and
  `actions` to simplify its page setup.
- Added fix inconsistent width layout on frontend.
- Documentation now reads the current version from `package.json` during builds
  instead of keeping release numbers in individual pages.
- Documentation checks now run from one script and validate every Mermaid
  diagram under `docs`.

### Fixed

- UI controller tests now run unmount hooks inside component setup, removing
  lifecycle warnings from the test run.
- Token tests no longer print credential-bearing API responses on assertion failures.
- The AI agents list now shows each token's expiry date or "No expiry".
- `dopbase run` now keeps interactive commands attached to the terminal, so
  tools such as Codex and Claude accept input instead of stopping at startup.

### Note

- Existing runner tokens remain without expiry. New runner tokens also have no
  expiry unless one is set. AI agent tokens still default to 30 days.
- The repository's `scripts/install.sh` helper was removed. Use the installer
  at `https://dopbase.com/install.sh`.

## 0.1.7 - 2026-09-20

[Dopbase](https://dopbase.com) 0.1.7 adds guided `.env` setup, TOML secret files, and Docker-ready
exports. It also refreshes the Admin UI branding, demo assets, and contributor
documentation.

### Added

- Added TOML support for `dopbase init`, `dopbase import`, and
  `dopbase export`, including `.toml` filename detection and `--format toml`.
- Added an interactive `dopbase init` flow that reads `./.env`, checks the
  active server and login, summarizes detected variables, creates a new project
  and environment, and asks whether to delete the imported file.
- Added Docker, JSON, YAML, and dotenv export formats.
- Added `dopbase export project/env --format docker --stdout` for explicit
  output format selection.
- Added an export-only Docker format for passing secrets to `docker run` or
  `docker exec` through `--env-file` without dotenv quotes changing values.
- Added web-ready MP4 and GIF versions of the Dopbase demo, including three
  video sizes, a short forum preview, and a README Demo section with a GIF
  preview and full video download.
- Added a Contributor Covenant 3.0 Code of Conduct with a private reporting
  process and enforcement guidelines.

### Improvement

- Reformatted CLI help constants as multiline strings so examples are easier to
  edit.
- Automatic hide when user want to update token while secrets revealed.
- Removed third-party attribution from Admin UI source comments and design
  token documentation so the interface is described as Dopbase's own system.
- The Admin UI now uses the updated Dopbase mark in authentication, navigation,
  and not-found screens.
- Bun scripts now use `action:target` names for development, builds, tests,
  linting, type checks, formatting checks, and previews.
- Backend release verification now discovers the CLI command tree from the
  built binary and checks both supported help forms for every command.
- The README now includes the complete top-level CLI reference, environment
  variables, and common startup examples.
- Removed duplicate frontend and backend tests while preserving behavior
  coverage.

## 0.1.6 - 2026-09-12

[Dopbase](https://dopbase.com) 0.1.6 adds JSON and YAML secret files, runtime cache maintenance, and
consistent project and environment references across the CLI and Admin UI.

### Added

- `dopbase init`, `dopbase secret import`, and `dopbase secret export` support
  dotenv, JSON, and YAML files. File extensions select the format automatically,
  or `--format` can set it explicitly.
- `dopbase cache list` shows safe metadata for the active server's encrypted
  runtime cache.
- `dopbase cache clean` removes entries older than 14 days by default, with
  options for a different age, a dry run, or complete cleanup.

### Improvement

- `dopbase init` now accepts one `PROJECT_NAME/ENVIRONMENT_NAME` target.
- `dopbase env create` now accepts one `PROJECT_REF/ENVIRONMENT_NAME` target.
  The previous two-argument forms are no longer accepted.
- Environment references can use an environment ID or an environment name
  qualified by either a project name or project ID.
- CLI usage and help now distinguish new resource names from references to
  existing resources.
- Server startup and update errors now give more specific recovery steps.

### Fixed

- The Admin UI now keeps project and environment selection in the URL, and row
  actions no longer select the item underneath them.
- Expired browser sessions now show a sign-in prompt instead of repeatedly
  sending requests with an expired CSRF token.

## 0.1.5 - 2026-09-11

Dopbase now supports more self-hosted connection formats, creates a recovery
archive before host-side factory resets, and uses clearer copy across the CLI,
Admin UI, API documentation, and public guides.

### Added

- `dopbase client connect` accepts explicit HTTP URLs and bare IPv4 or IPv6
  addresses with optional ports. Bare IP addresses use HTTP by default.
- `dopbase admin factory-reset` saves the complete data directory as a ZIP
  before removing it. Pass `--no-backup` to reset without creating the archive.

### Improvement

- `dopbase run -t <TOKEN>` is now a short form of `--token <TOKEN>`.
- `dopbase -v` now prints the installed version as `v<version>`. The existing
  `-V` and `--version` flags use the same output.
- CLI errors, prompts, and help text provide clearer recovery steps and use
  consistent terms.
- Frontend copy, OpenAPI descriptions, source comments, and public
  documentation use shorter, more direct language.

### Security

- The CLI warns before connecting over HTTP because the transport does not
  protect credentials or secrets. HTTPS remains the recommended protocol.

## 0.1.3 - 2026-09-09

Dopbase 0.1.3 improves CLI output and credential handling, keeps API routes in
one shared catalog, expands the AI agent documentation, and trims release
dependencies.

### Improvement

- CLI list and detail commands now use readable tables, labeled fields, and
  concise result messages by default. `--json` keeps the existing
  machine-readable response shapes.
- Password and secret prompts show masked input. Interactive
  `dopbase secret set --stdin` explains how to finish entering a value, while
  piped input remains unchanged.
- `dopbase login --token` can save a runner token in the encrypted local
  credential store. `dopbase run --token <TOKEN>` provides a one-off override.
- Backend route paths now come from one shared catalog used by the server,
  OpenAPI annotations, and CLI requests.
- OpenAPI labels and metadata are clearer, and wide documentation tables can be
  expanded for easier reading.
- Added guides for AI agent access and supported environment variables.
- Reduced application dependencies and tightened release build settings.

### Security

- Runtime authentication now resolves `--token`, then `DOPBASE_TOKEN`, then
  the saved credential. Command-line tokens remain intended for one-off use
  because process inspection and shell history may expose them.

## 0.1.2 - 2026-09-09

[Dopbase](https://dopbase.com) 0.1.2 adds an offline, root-authorized factory reset, switches new
environments to short random IDs, removes native Windows packaging, and
standardizes pull request and release notes.

### Improvement

- Added `dopbase admin factory-reset` for root-authorized, offline instance
  resets from the server host.
- New environments receive random six-digit IDs such as `env_482731`. Existing
  IDs continue to work.
- The Admin UI shows the selected environment ID with a copy button and focuses
  the name field when a project or environment dialog opens.
- `dopbase server logs --watch` and `-w` replace `--follow` and `-f`. The old
  flags are no longer accepted.
- Pull request descriptions now follow a checked repository template. Release
  notes use the matching changelog section and link to the complete comparison
  between versions.

### Note

- Removed native Windows release archives and the PowerShell installer. Windows
  users must run Dopbase in a Linux container with Docker.

## 0.1.1 - 2026-09-08

### Added

- Added `dopbase server logs` for reading, following, and clearing background
  server output.
- Added command-specific help and examples when required CLI arguments or
  subcommands are missing.
- Published a CLI cheat sheet, architecture documentation, and monthly public
  security summaries.

### Changed

- Moved local server commands under `dopbase server`: `start` runs in the
  foreground, while `up`, `down`, `status`, and `logs` manage a background
  server. The old `serve`, `serve --background`, and `stop` commands are no
  longer supported.
- Fixed the SQLite database location at `<data-dir>/dopbase.db` and replaced
  `--bind-address` and `--database-url` with separate host and port settings.
  The matching legacy configuration keys and environment variables are no
  longer supported.
- Updated the command reference and examples for the new server commands and
  made wide documentation tables scroll on smaller screens.

### Fixed

- Prevented server status checks from creating missing database or lock files.

### Security

- Required HTTPS for remote client and public server URLs while keeping HTTP
  available for loopback addresses. Client requests no longer follow redirects.
- Rate-limited password re-verification, restricted post-login redirects to
  same-origin paths, and removed deleted secret data from SQLite files after
  restores and factory resets.
- Added content security, frame, content-type, referrer, and API cache-control
  response headers.

## 0.1.0 - 2026-09-06

### Added

- Static root/admin/member permissions, browser-based user administration,
  metadata-only AI service accounts with expiring bearer tokens, and the
  authenticated `/api/v1/status` summary.
- Console user-role selection, AI account creation/deletion, instance counts,
  and root-only Danger Zone visibility.
- User guides for account management, role permissions, instance status,
  and factory-reset confirmations.

### Changed

- Replaced the boxed server startup banner with plain startup lines and
  updated documentation examples to match.

## 0.0.15 - 2026-09-06

### Added

- Admin UI component system with solid borderless buttons, filled fields with
  inline labels, borderless badges, and new toggle and checkbox primitives,
  all using the Dopbase purple accent.
- The "Edit as .env" view is now a full editor shell with a filename tab and
  unsaved-changes dot, active-line gutter highlight, a status bar with cursor
  position and problem counts, a problems strip, and Cmd/Ctrl+S to save.

### Fixed

- Equalized `DbInput` and `DbSelect` field heights.
- Selecting a project now reliably opens its first environment instead of
  getting stuck on a stale environment left over from the previous project.

## 0.0.14 - 2026-09-05

### Added

- Encrypted backup creation, upload, download, deletion, and restoration through
  the Admin UI, REST API, and CLI.
- First-run disaster recovery from a backup archive using the one-time setup
  token and the source server's master key.
- An encrypted, server-scoped CLI run cache for explicitly requested offline
  secret injection.

### Changed

- Rekey cross-server backup imports to the target server's master key while
  preserving secret values and the active administrator session.
- Expanded backup, restore, storage, audit, and CLI documentation, including a
  dedicated disaster-recovery guide.
- Simplified frontend and binary build command names and refreshed the repository
  banner.

### Security

- Validate backup authentication, manifests, SQLite integrity, schema migrations,
  archive sizes, and setup authorization before modifying live data.
- Apply restores through disposable database connections so cancellation cannot
  return unsafe connection state to the application pool.

## 0.0.13 - 2026-09-04

### Added

- Encrypted, server-scoped CLI sessions with cached identity metadata and safe
  offline status reporting.
- Server-scoped default environments for `dopbase run`, with explicit argument
  and `DOPBASE_ENV` precedence.
- Single-instance server locking and branded foreground and background startup
  banners.

### Changed

- Made server switching validate and confirm the destination, coordinate with
  matching local servers, and clear obsolete sessions and environment defaults.
- Required interactive password confirmation before CLI secret reveal and export
  operations return plaintext values.
- Refreshed Dopbase branding, CLI documentation, and frontend/backend build
  commands.

## 0.0.12 - 2026-09-01

### Added

- Revision-protected secret import previews that reject stale replace operations.
- Windows x64 release archives and a checksum-verifying PowerShell installer.
- Session-history retention with automatic cleanup after 30 days.

### Changed

- Serialized concurrent secret writes and token revocations so versions and audit
  records remain consistent.
- Made project, environment, authentication, and audit mutations transactional.
- Moved password hashing and verification to bounded blocking workers.
- Hardened daemon PID ownership, private-file writes, and rate-limiter storage.
- Cancelled stale Admin UI requests and queued concurrent reauthentication work.
- Expanded release verification across Linux, macOS, and Windows artifacts.

## 0.0.8 - 2026-08-30

### Added

- Configurable server host and port through CLI flags, `server.toml`, and
  environment variables, including automatic public URL derivation for
  loopback addresses.
- Background server operation with PID and log files, graceful shutdown via
  `dopbase stop`, stale PID cleanup, and startup failure reporting.
- Informational `dopbase update` checks for newer GitHub releases.
- Configuration and CLI controls for enabling the Swagger UI and OpenAPI
  document when required.
- A dedicated Admin UI page for reviewing imported secrets.

### Changed

- The default server port is now **8840** instead of 8376.
- Swagger UI and OpenAPI documents are disabled by default.
- Expanded generated endpoint documentation and moved HTTP error coverage into
  integration tests.
- Refined workspace and dialog presentation throughout the Admin UI.
- Streamlined backend dependencies and adopted shared Rust formatting rules.

## 0.0.7 - 2026-08-29

### Added

- Public documentation for CLI commands, REST API endpoints, security,
  encryption keys, backups, audit events, and troubleshooting.
- Operational guides for installation, configuration, project workflows, and
  self-hosting.
- Initial release changelog and project branding.

### Changed

- Updated the roadmap, open-source status, development guidance, and usage
  documentation to reflect the implemented v0.1 command and API surface.

## 0.0.6 - 2026-08-29

### Added

- Complete Admin UI routing and boot flow with authentication and dashboard
  layouts.
- Instance setup, administrator login, account and session management, audit
  events, and instance status screens.
- Project and environment navigation with secret and runner token management.
- Dotenv parsing, syntax highlighting, import/export workflows, and environment
  file editing.
- Typed frontend API clients, session state, reauthentication flows, shared UI
  components, and application icons.
- Frontend tests covering authentication, workspace workflows, secret
  management, dotenv handling, formatting, and HTTP behavior.

### Changed

- Replaced the starter interface with the Dopbase design theme and application
  shell.

## 0.0.5 - 2026-08-29

### Added

- CLI commands for serving Dopbase and managing authentication, projects,
  environments, secrets, and runner tokens.
- A CLI API client, local client configuration, and dotenv parsing and
  serialization.
- End-to-end backend workflow and application verification tests.
- The composed Dopbase binary and supporting database service integration.

## 0.0.4 - 2026-08-29

### Added

- Versioned REST API modules for health checks, authentication, instance
  bootstrap, projects, environments, secrets, runner tokens, audit events, and
  instance status.
- Contracts, validation errors, persistence, business logic, HTTP handlers,
  OpenAPI schemas, and route assembly for each API module.

## 0.0.3 - 2026-08-29

### Added

- Layered server configuration with shared constants, resource limits, error
  codes, and token prefixes.
- Authentication extractors, secure token utilities, request rate limiting,
  envelope encryption, and shared audit recording.
- Stable HTTP response envelopes and error responses.
- Shared authentication, resource, and secret models.
- Application state, server lifecycle management, router composition, and an
  embedded fallback UI.

## 0.0.2 - 2026-08-29

### Added

- Cross-platform release automation and a release installer for Linux and
  macOS on x64 and ARM64.
- Installer tests, a backend test container, and a combined development runner.
- Initial database migrations for instance metadata, administrators, sessions,
  projects, environments, secrets, runner tokens, audit events, and environment
  layouts.
- Migration operation documentation and the v0.1 implementation roadmap.

## 0.0.1 - 2026-08-28

### Added

- Initial Rust backend and Vue Admin UI project scaffold.
- Project README, contribution guidelines, license, security policy, and legal
  notices.
- Initial public documentation site, product boundaries, roadmap, CLI and API
  plans, self-hosting guidance, and reference documentation.
