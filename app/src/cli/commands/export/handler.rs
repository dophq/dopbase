use crate::cli::{
  commands::{SelectionOptions, environment, select},
  output,
};
use crate::{
  cli::{client, local_config, secret_format},
  constants::api,
  models::SecretInput,
  utils::private_file,
};
use anyhow::{Context, Result, bail};
use secret_format::ExportFormat;
use serde_json::{Value, json};

pub(crate) async fn execute(
  server: &local_config::ResolvedServer,
  args: ExportArgs,
  json_output: bool,
) -> Result<i32> {
  let ExportArgs {
    environment,
    output,
    stdout,
    format,
    force,
    raw,
    only,
    allow_missing,
  } = args;
  if output.is_none() && !stdout {
    bail!("export requires --output <FILE> or --stdout");
  }
  if stdout && json_output {
    bail!("--stdout and --json cannot be combined");
  }
  let format = ExportFormat::for_output(output.as_deref(), format);
  let environment = server.environment(environment)?.reference;
  // Opened before signing in, so an existing file is refused before any
  // secret is fetched.
  let file = output
    .as_deref()
    .map(|path| private_file::Pending::create(path, force))
    .transpose()?;
  let api = client::export_client(server).await?;
  let env = environment::resolve_environment(&api, &environment).await?;
  let id = environment::env_id(&env)?;
  // Final values, as `dopbase run` gets them, unless asked for the stored text.
  let path = api::secrets::export_for(id, raw, &only);
  let data = api.read_values(&path).await?;
  let mut entries = pick(parse_entries(&data)?, &only, allow_missing)?;
  if matches!(format, ExportFormat::Shell) {
    entries = shell_names(entries, only)?;
  }
  let rendered = secret_format::render(&entries, format)?;
  if stdout {
    // A reader such as `head` may close the pipe once it has what it needs.
    if let Err(error) = output::print_raw(&rendered)
      && !output::is_broken_pipe(&error)
    {
      return Err(error);
    }
  } else if let Some(mut file) = file {
    file.write_all(rendered.as_bytes())?;
    let path = file.path().to_owned();
    file.commit()?;
    if json_output {
      output::print_json(&json!({"output":path,"secret_count":entries.len()}))?;
    } else {
      output::print_success(&format!(
        "Exported {} secret(s) to {}.",
        entries.len(),
        path.display()
      ));
    }
  }
  Ok(0)
}

/// Keeps the `--only` keys. A named key that isn't stored stops the export
/// before anything is written, unless `allow_missing`, which warns instead.
/// The server already sent only these keys; a server older than the `keys`
/// filter sends them all, so they are filtered here too. Without `--raw` the
/// server filled in references from the whole environment, so a kept key
/// that points at a dropped one still comes out complete. With `--raw` it
/// keeps the `${KEY}` text.
fn pick(
  entries: Vec<SecretInput>,
  only: &[String],
  allow_missing: bool,
) -> Result<Vec<SecretInput>> {
  if only.is_empty() {
    return Ok(entries);
  }
  let mut missing: Vec<&str> = only
    .iter()
    .map(String::as_str)
    .filter(|key| !entries.iter().any(|entry| entry.key == *key))
    .collect();
  missing.sort_unstable();
  missing.dedup();
  if !missing.is_empty() {
    if !allow_missing {
      bail!(
        "--only key(s) not stored in this environment: {}. Nothing was written. Pass --allow-missing to export the rest.",
        missing.join(", ")
      );
    }
    output::print_warning(&format!(
      "--only key(s) not stored, skipped: {}",
      missing.join(", ")
    ));
  }
  Ok(
    entries
      .into_iter()
      .filter(|entry| only.contains(&entry.key))
      .collect(),
  )
}

/// Shell output is made for `eval`, which sets every name in the caller's
/// own shell, where it stays after the command ends. So it follows the name
/// rules of `dopbase run`: reserved names such as `PATH` are always left
/// out, names that load code such as `PROMPT_COMMAND` only come out when
/// `--only` names them, and names that change how programs run get a
/// warning. `pick` has already reported the missing `--only` keys.
fn shell_names(
  entries: Vec<SecretInput>,
  only: Vec<String>,
) -> Result<Vec<SecretInput>> {
  let options = SelectionOptions {
    only,
    allow_missing: true,
    ..SelectionOptions::default()
  };
  // Nothing is preserved, so the parent's environment is never asked.
  let selection = select(entries, &options, |_| false)?;
  if !selection.skipped.is_empty() {
    output::print_warning(&format!(
      "left out reserved name(s): {}",
      selection.skipped.join(", ")
    ));
  }
  if !selection.blocked.is_empty() {
    output::print_warning(&format!(
      "left out name(s) that can load code: {}. Name them in --only to export them.",
      selection.blocked.join(", ")
    ));
  }
  if !selection.dangerous.is_empty() {
    output::print_warning(&format!(
      "these names can change how programs load or run: {}",
      selection.dangerous.join(", ")
    ));
  }
  Ok(selection.inject)
}

fn parse_entries(value: &Value) -> Result<Vec<SecretInput>> {
  let entries = value
    .get("entries")
    .and_then(Value::as_array)
    .context("response did not contain entries")?;
  entries
    .iter()
    .map(|entry| {
      Ok(SecretInput {
        key: entry
          .get("key")
          .and_then(Value::as_str)
          .context("entry has no key")?
          .into(),
        value: entry
          .get("value")
          .and_then(Value::as_str)
          .context("entry has no value")?
          .into(),
      })
    })
    .collect()
}
use super::ExportArgs;
