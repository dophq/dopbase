use crate::cli::{commands::environment, output};
use crate::{
  cli::{client, local_config, secret_format},
  constants::api,
  models::SecretInput,
};
use anyhow::{Context, Result, bail};
use reqwest::Method;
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
  let api = client::export_client(server).await?;
  let env = environment::resolve_environment(&api, &environment).await?;
  let id = environment::env_id(&env)?;
  // Final values, as `dopbase run` gets them, unless asked for the stored text.
  let path = if raw {
    api::secrets::export(id)
  } else {
    api::secrets::export_resolved(id)
  };
  let data = api.request(Method::POST, &path, None).await?;
  let entries = pick(parse_entries(&data)?, &only, allow_missing)?;
  let rendered = secret_format::render(&entries, format)?;
  if stdout {
    // A reader such as `head` may close the pipe once it has what it needs.
    if let Err(error) = output::print_raw(&rendered)
      && !output::is_broken_pipe(&error)
    {
      return Err(error);
    }
  } else if let Some(path) = output {
    output::write_private(&path, rendered.as_bytes(), force)?;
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
/// Without `--raw` the server filled in references from the whole
/// environment, so a kept key that points at a dropped one still comes out
/// complete. With `--raw` it keeps the `${KEY}` text.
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
