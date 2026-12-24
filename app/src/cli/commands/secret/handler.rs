use super::{RollbackTarget, SecretCommand, args::HISTORY_LIMIT};
use crate::cli::{commands::environment, output, prompt, secret_file};
use crate::utils::{env_layout::valid_key, private_file::Pending};
use crate::{
  cli::{client, local_config},
  constants::api as api_paths,
  modules::secrets::model::{GenerateSpec, SecretFile, SecretFileInput},
};
use anyhow::{Context, Result, bail};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io::{self, IsTerminal};
use zeroize::Zeroizing;

/// The body of a secret write: a value, or `generate` for the server to
/// make one. `file` marks the value as a file. Leaving `value` out when
/// generating means a server too old for `generate` refuses the request
/// instead of storing an empty secret.
#[derive(Serialize)]
struct SetSecret<'a> {
  #[serde(skip_serializing_if = "Option::is_none")]
  value: Option<&'a str>,
  #[serde(skip_serializing_if = "Option::is_none")]
  generate: Option<GenerateSpec>,
  #[serde(skip_serializing_if = "Option::is_none")]
  file: Option<&'a SecretFileInput>,
}

/// What a secret write answers with.
#[derive(Deserialize)]
struct Saved {
  version: i64,
  #[serde(default)]
  file: Option<SecretFile>,
}

/// A revealed value and, for a file secret, the file it came from.
#[derive(Deserialize)]
struct Revealed {
  value: String,
  #[serde(default)]
  file: Option<SecretFile>,
}

/// The file tag of a secret or version in an API answer, if it has one.
fn file_of(secret: &Value) -> Option<SecretFile> {
  secret
    .get("file")
    .and_then(|file| SecretFile::deserialize(file).ok())
}

/// What `secret delete --json` prints. The server's answer has no data.
#[derive(Serialize)]
struct DeletedOutput<'a> {
  key: &'a str,
  deleted: bool,
}

/// Prints a revealed value, or writes it to `file`: the original file for
/// a file secret, the value as text for any other.
fn show_revealed(
  data: Value,
  file: Option<Pending>,
  json_output: bool,
) -> Result<()> {
  let Some(mut file) = file else {
    return if json_output {
      output::print_json(&data)
    } else {
      output::print_raw(&output::string(&data, "value"))
    };
  };
  let revealed: Revealed =
    serde_json::from_value(data).context("unexpected secret reveal response")?;
  let value = Zeroizing::new(revealed.value);
  let bytes = secret_file::contents(&value, revealed.file.as_ref())?;
  file.write_all(&bytes)?;
  let path = file.path().to_owned();
  file.commit()?;
  output::print_success(&format!(
    "Wrote {} ({})",
    path.display(),
    secret_file::format_size(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
  ));
  Ok(())
}

/// Refuses a key the server would refuse, before any prompt asks for a
/// value. A lone argument that can't be a key is an environment whose key
/// was left out, as in `dopbase secret set payment-service/production`.
fn check_key(command: &SecretCommand) -> Result<()> {
  let Some(key) = command.key() else {
    return Ok(());
  };
  if valid_key(key) {
    return Ok(());
  }
  if !command.has_environment() {
    let name = match command {
      SecretCommand::Set { .. } => "set",
      SecretCommand::Get { .. } => "get",
      SecretCommand::History { .. } => "history",
      SecretCommand::Rollback { .. } => "rollback",
      SecretCommand::Delete { .. } | SecretCommand::List { .. } => "delete",
    };
    bail!(
      "KEY is missing. {} is an environment, not a secret key. Run: dopbase secret {name} {} API_KEY",
      output::printable(key),
      output::printable(key)
    );
  }
  bail!(
    "{} isn't a secret key. Keys use letters, digits and underscores and can't start with a digit",
    output::printable(key)
  )
}

pub(crate) async fn execute(
  mut command: SecretCommand,
  server: &local_config::ResolvedServer,
  json_output: bool,
) -> Result<i32> {
  check_key(&command)?;
  // Settled before signing in, so a missing environment fails first.
  let environment = server
    .environment(command.environment_mut().take())?
    .reference;
  // Opened before signing in, so an existing file is refused before the
  // password prompt and the reveal.
  let reveal_file = match &command {
    SecretCommand::Get {
      output: Some(path),
      force,
      ..
    } => {
      if json_output {
        bail!("--output and --json cannot be combined");
      }
      Some(Pending::create(path, *force)?)
    }
    _ => None,
  };
  let api = if matches!(&command, SecretCommand::Get { reveal: true, .. }) {
    client::recently_authenticated_client(server).await?
  } else if matches!(
    &command,
    SecretCommand::List { .. }
      | SecretCommand::Get { reveal: false, .. }
      | SecretCommand::History { .. }
  ) {
    client::metadata_client(server).await?
  } else {
    client::human_client(server).await?
  };
  match command {
    SecretCommand::List { .. } => {
      let env = environment::resolve_environment(&api, &environment).await?;
      let data = api
        .request(
          Method::GET,
          &api_paths::secrets::collection(environment::env_id(&env)?),
          None,
        )
        .await?;
      if json_output {
        output::print_json(&data)?;
      } else {
        let secrets = output::array(&data);
        // The FILE column shows only when the environment holds a file.
        let files: Vec<Option<SecretFile>> = secrets.iter().map(file_of).collect();
        let any_file = files.iter().any(Option::is_some);
        let rows = secrets
          .iter()
          .zip(&files)
          .map(|(secret, file)| {
            let mut row = vec![
              output::string(secret, "key"),
              secret
                .get("version")
                .and_then(Value::as_i64)
                .unwrap_or_default()
                .to_string(),
              output::timestamp(secret, "updatedAt"),
            ];
            if any_file {
              row.push(file.as_ref().map_or_else(String::new, |file| {
                output::printable(&secret_file::describe(file))
              }));
            }
            row
          })
          .collect::<Vec<_>>();
        let headers: &[&str] = if any_file {
          &["KEY", "VERSION", "UPDATED", "FILE"]
        } else {
          &["KEY", "VERSION", "UPDATED"]
        };
        output::print_table(
          headers,
          &rows,
          &format!("No secrets found in {environment}."),
          &format!("{} secret(s)", rows.len()),
        );
      }
    }
    SecretCommand::Set {
      environment: _,
      key,
      stdin,
      file,
      generate,
    } => {
      // A file is read before anything else, so a file that can't be
      // stored stops the command without touching the server.
      let local = file.as_deref().map(secret_file::read).transpose()?;
      let typed = match (&local, generate) {
        (Some(_), _) | (None, Some(_)) => None,
        (None, None) if stdin => Some(Zeroizing::new(prompt::read_secret_stdin(&key)?)),
        (None, None) => {
          if !io::stdin().is_terminal() {
            bail!("use --stdin, --file or --generate when setting a secret non-interactively");
          }
          Some(prompt::password(
            "Secret value:",
            true,
            client::CliCancelled::SecretInput,
          )?)
        }
      };
      let value: Option<&str> = match (&local, &typed) {
        (Some(local), _) => Some(&local.value),
        (None, Some(typed)) => Some(typed),
        (None, None) => None,
      };
      let env = environment::resolve_environment(&api, &environment).await?;
      let data = api
        .request_json(
          Method::PUT,
          &api_paths::secrets::item(environment::env_id(&env)?, &key),
          &SetSecret {
            value,
            generate,
            file: local.as_ref().map(|local| &local.tag),
          },
        )
        .await
        .map_err(|error| refused_generate(error, generate.is_some()))?;
      if json_output {
        output::print_json(&data)?;
      } else {
        let saved: Saved = serde_json::from_value(data).context("unexpected secret response")?;
        output::print_success(&format!("Saved {key} in {environment}."));
        let mut fields = vec![("Version:", saved.version.to_string())];
        if let Some(spec) = generate {
          fields.push((
            "Generated:",
            format!("{}, {} bytes", spec.format.as_str(), spec.bytes),
          ));
        }
        if let Some(file) = &saved.file {
          fields.push((
            "File:",
            format!(
              "{} ({}, stored as {})",
              output::printable(&file.name),
              secret_file::format_size(u64::try_from(file.size).unwrap_or_default()),
              file.encoding.as_str()
            ),
          ));
        }
        output::print_fields(&fields);
        if local.is_some() && saved.file.is_none() {
          output::print_warning(
            "This server is too old to remember files. The value was stored as a plain secret.",
          );
        }
      }
    }
    SecretCommand::Get {
      environment: _,
      key,
      reveal,
      output: _,
      force: _,
      version: Some(version),
    } => {
      let env = environment::resolve_environment(&api, &environment).await?;
      let env_id = environment::env_id(&env)?;
      if reveal {
        let data = api
          .request(
            Method::POST,
            &api_paths::secrets::version_reveal(env_id, &key, version),
            None,
          )
          .await?;
        show_revealed(data, reveal_file, json_output)?;
      } else {
        let Some(item) = find_version(&api, env_id, &key, version).await? else {
          bail!("version {version} of {key} was not found in {environment}");
        };
        if json_output {
          output::print_json(&item)?;
        } else {
          let mut fields = vec![
            ("Key:", output::printable(&key)),
            ("Version:", version.to_string()),
            ("Change:", change_label(&item)),
            ("By:", actor_label(&item)),
            ("Saved:", output::timestamp(&item, "createdAt")),
            ("Status:", status_label(&item).into()),
          ];
          if let Some(file) = file_of(&item) {
            fields.push(("File:", output::printable(&secret_file::describe(&file))));
          }
          output::print_fields(&fields);
        }
      }
    }
    SecretCommand::Get {
      environment: _,
      key,
      reveal,
      output: _,
      force: _,
      version: None,
    } => {
      let env = environment::resolve_environment(&api, &environment).await?;
      let action = if reveal {
        api_paths::secrets::reveal(environment::env_id(&env)?, &key)
      } else {
        api_paths::secrets::item(environment::env_id(&env)?, &key)
      };
      let data = api
        .request(
          if reveal { Method::POST } else { Method::GET },
          &action,
          None,
        )
        .await?;
      if reveal {
        show_revealed(data, reveal_file, json_output)?;
      } else if json_output {
        output::print_json(&data)?;
      } else {
        let mut fields = vec![
          ("Key:", output::string(&data, "key")),
          (
            "Version:",
            data
              .get("version")
              .and_then(Value::as_i64)
              .unwrap_or_default()
              .to_string(),
          ),
        ];
        if let Some(file) = file_of(&data) {
          fields.push(("File:", output::printable(&secret_file::describe(&file))));
        }
        fields.push(("Created:", output::timestamp(&data, "createdAt")));
        fields.push(("Updated:", output::timestamp(&data, "updatedAt")));
        output::print_fields(&fields);
      }
    }
    SecretCommand::History {
      environment: _,
      key,
      limit,
      before,
    } => {
      let env = environment::resolve_environment(&api, &environment).await?;
      let page = api
        .request(
          Method::GET,
          &versions_path(environment::env_id(&env)?, &key, limit, before),
          None,
        )
        .await?;
      let items = page
        .get("items")
        .and_then(Value::as_array)
        .context("unexpected secret history response")?;
      if json_output {
        output::print_json(&page)?;
      } else {
        let rows = items
          .iter()
          .map(|item| {
            vec![
              format!("v{}", version_of(item)),
              change_label(item),
              actor_label(item),
              output::timestamp(item, "createdAt"),
              status_label(item).into(),
            ]
          })
          .collect::<Vec<_>>();
        output::print_table(
          &["VERSION", "CHANGE", "BY", "SAVED", "STATUS"],
          &rows,
          &format!("No versions of {key} found."),
          &format!("{} version(s)", rows.len()),
        );
      }
      if let Some(next) = page.get("nextBefore").and_then(Value::as_i64) {
        let mut command = format!(
          "dopbase secret history {} {}",
          output::shell_quote(&environment),
          output::shell_quote(&key)
        );
        if limit != HISTORY_LIMIT {
          command.push_str(&format!(" --limit {limit}"));
        }
        command.push_str(&format!(" --before {next}"));
        output::print_info(&format!(
          "More versions exist. Next page: {}",
          output::printable(&command)
        ));
      }
    }
    SecretCommand::Rollback {
      target: RollbackTarget { key, version, .. },
      yes,
    } => {
      if yes && version.is_none() {
        bail!("--yes needs a VERSION. Run `dopbase secret history` to find one");
      }
      if version.is_none() && !io::stdin().is_terminal() {
        bail!(
          "pass VERSION when running non-interactively. Run `dopbase secret history` to find one"
        );
      }
      let env = environment::resolve_environment(&api, &environment).await?;
      let env_id = environment::env_id(&env)?;
      let page = api
        .request(Method::GET, &versions_path(env_id, &key, 200, None), None)
        .await?;
      let items = page
        .get("items")
        .and_then(Value::as_array)
        .context("unexpected secret history response")?;
      let current = items
        .iter()
        .find(|item| item.get("current").and_then(Value::as_bool) == Some(true))
        .context("unexpected secret history response: no current version")?
        .clone();
      let target = match version {
        Some(version) => match items.iter().find(|item| version_of(item) == version) {
          Some(item) => item.clone(),
          None => find_version(&api, env_id, &key, version)
            .await?
            .with_context(|| {
              format!("version {version} of {key} was not found in {environment}")
            })?,
        },
        None => {
          let choices: Vec<&Value> = items
            .iter()
            .filter(|item| is_true(item, "restorable") && !is_true(item, "current"))
            .collect();
          if choices.is_empty() {
            bail!("{key} has no earlier version to roll back to");
          }
          let labels = choices
            .iter()
            .map(|item| {
              format!(
                "v{}  {}  {}  {}",
                version_of(item),
                change_label(item),
                actor_label(item),
                output::timestamp(item, "createdAt")
              )
            })
            .collect();
          let index = prompt::select(
            &format!("Roll back {} to which version?", output::printable(&key)),
            labels,
            client::CliCancelled::Confirmation,
          )?;
          choices[index].clone()
        }
      };
      let target_version = version_of(&target);
      if is_true(&target, "current") {
        bail!("v{target_version} is already the current value of {key}");
      }
      if !is_true(&target, "restorable") {
        bail!(
          "v{target_version} of {key} is past the retention limit, so its value is no longer stored"
        );
      }
      let current_version = version_of(&current);
      if !json_output {
        output::print_text(&format!(
          "Roll back {} in {}",
          output::printable(&key),
          output::printable(&environment)
        ));
        output::print_fields(&[
          ("  Current:", describe_version(&current)),
          ("  Restore:", describe_version(&target)),
          (
            "  Result:",
            format!(
              "saved as v{} with the value from v{target_version}",
              current_version + 1
            ),
          ),
        ]);
      }
      prompt::confirm(
        &format!(
          "Roll back {} to v{target_version}?",
          output::printable(&key)
        ),
        yes,
      )?;
      let data = api
        .request(
          Method::POST,
          &api_paths::secrets::rollback(env_id, &key),
          Some(json!({"version": target_version, "expectedVersion": current_version})),
        )
        .await?;
      if json_output {
        output::print_json(&data)?;
      } else {
        output::print_success(&format!(
          "Rolled back {} to the value from v{target_version}. Current version: v{}.",
          output::printable(&key),
          version_of(&data)
        ));
        output::print_info(
          "Running `dopbase run` processes keep the old value until they restart.",
        );
      }
    }
    SecretCommand::Delete {
      environment: _,
      key,
      yes,
    } => {
      prompt::confirm(&format!("Delete secret {key} from {environment}?"), yes)?;
      let env = environment::resolve_environment(&api, &environment).await?;
      api
        .request(
          Method::DELETE,
          &api_paths::secrets::item(environment::env_id(&env)?, &key),
          None,
        )
        .await?;
      if json_output {
        output::print_json(&serde_json::to_value(DeletedOutput {
          key: &key,
          deleted: true,
        })?)?;
      } else {
        output::print_success(&format!("Deleted {key} from {environment}."));
      }
    }
  }
  Ok(0)
}

fn versions_path(
  env_id: &str,
  key: &str,
  limit: u32,
  before: Option<i64>,
) -> String {
  let limit = limit.to_string();
  let before = before
    .map(|version| version.to_string())
    .unwrap_or_default();
  api_paths::secrets::versions(env_id, key, &[("limit", &limit), ("before", &before)])
}

/// Fetches the metadata of one version, wherever it sits in the history.
async fn find_version(
  api: &client::ApiClient,
  env_id: &str,
  key: &str,
  version: i64,
) -> Result<Option<Value>> {
  let page = api
    .request(
      Method::GET,
      // Nothing is above `i64::MAX`, so there `None` asks for the newest
      // version, which is the right page.
      &versions_path(env_id, key, 1, version.checked_add(1)),
      None,
    )
    .await?;
  Ok(
    page
      .get("items")
      .and_then(Value::as_array)
      .and_then(|items| items.first())
      .filter(|item| version_of(item) == version)
      .cloned(),
  )
}

fn version_of(item: &Value) -> i64 {
  item
    .get("version")
    .and_then(Value::as_i64)
    .unwrap_or_default()
}

fn is_true(
  item: &Value,
  field: &str,
) -> bool {
  item.get(field).and_then(Value::as_bool) == Some(true)
}

fn change_label(item: &Value) -> String {
  match item.get("changeType").and_then(Value::as_str) {
    Some("rolled_back") => match item.get("sourceVersion").and_then(Value::as_i64) {
      Some(source) => format!("rolled back from v{source}"),
      None => "rolled back".into(),
    },
    Some("legacy") => "before history".into(),
    Some(change) => output::printable(change),
    None => "-".into(),
  }
}

fn actor_label(item: &Value) -> String {
  match item.get("actorLabel").and_then(Value::as_str) {
    Some(label) => output::printable(label),
    None if item.get("actorType").and_then(Value::as_str) == Some("system") => "-".into(),
    None => output::string(item, "actorType"),
  }
}

fn status_label(item: &Value) -> &'static str {
  if is_true(item, "current") {
    "current"
  } else if is_true(item, "restorable") {
    "available"
  } else {
    "expired"
  }
}

/// A server older than --generate parses the body as `{ value }` and answers
/// 422 without a JSON body, which alone doesn't say what went wrong. A
/// current server can't give --generate a 422: the CLI checks the key, the
/// format and the size first.
fn refused_generate(
  error: anyhow::Error,
  generating: bool,
) -> anyhow::Error {
  if generating
    && client::response_status(&error) == Some(reqwest::StatusCode::UNPROCESSABLE_ENTITY)
  {
    error.context(
      "The server refused --generate. It may be older than this CLI: upgrade it, or set the value with --stdin or --file",
    )
  } else {
    error
  }
}

fn describe_version(item: &Value) -> String {
  format!(
    "v{}  {}, {}, {}",
    version_of(item),
    change_label(item),
    actor_label(item),
    output::timestamp(item, "createdAt")
  )
}
