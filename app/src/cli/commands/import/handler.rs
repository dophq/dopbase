use crate::cli::{commands::environment, output, prompt};
use crate::{
  cli::{client, local_config, secret_format},
  constants::api,
};
use anyhow::Result;
use reqwest::Method;
use secret_format::SecretFormat;
use serde_json::{Value, json};

/// The keys an import answer lists under `field`.
fn keys<'a>(
  data: &'a Value,
  field: &str,
) -> Vec<&'a str> {
  data
    .get(field)
    .and_then(Value::as_array)
    .map(|keys| keys.iter().filter_map(Value::as_str).collect())
    .unwrap_or_default()
}

pub(crate) async fn execute(
  server: &local_config::ResolvedServer,
  args: ImportArgs,
  json_output: bool,
) -> Result<i32> {
  let ImportArgs {
    environment,
    path,
    format,
    dry_run,
    replace,
    yes,
  } = args;
  let format = SecretFormat::for_input(&path, format)?;
  let environment = server.environment(environment)?.reference;
  let api = client::human_client(server).await?;
  let env = environment::resolve_environment(&api, &environment).await?;
  let id = environment::env_id(&env)?;
  let entries = secret_format::read(&path, Some(format))?;
  let mode = if replace { "replace" } else { "merge" };
  let endpoint = api::secrets::import(id);
  let mut expected_revision = None;
  if replace && !dry_run {
    let preview = api
      .request(
        Method::POST,
        &endpoint,
        Some(json!({"mode":mode,"dryRun":true,"entries":entries})),
      )
      .await?;
    expected_revision = preview
      .get("revision")
      .and_then(Value::as_str)
      .map(str::to_owned);
    let deleted = keys(&preview, "deletedKeys");
    if !deleted.is_empty() {
      // A file secret is marked, so losing a keystore doesn't hide in a list
      // of names.
      let files = keys(&preview, "fileKeys");
      output::print_warning(&format!(
        "Replace will delete: {}",
        deleted
          .iter()
          .map(|key| if files.contains(key) {
            format!("{key} (file)")
          } else {
            (*key).to_owned()
          })
          .collect::<Vec<_>>()
          .join(", ")
      ));
      prompt::confirm("Apply this replacement?", yes)?;
    }
  }
  let data = api
    .request(
      Method::POST,
      &endpoint,
      Some(json!({"mode":mode,"dryRun":dry_run,"entries":entries,"expectedRevision":expected_revision})),
    )
    .await?;
  if json_output {
    output::print_json(&data)?;
  } else {
    let count = |field: &str| {
      data
        .get(field)
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
        .to_string()
    };
    if dry_run {
      output::print_text("Dry run complete. No changes were applied.");
    } else {
      output::print_success(&format!("Imported secrets into {environment}."));
    }
    output::print_fields(&[
      ("Mode:", mode.into()),
      ("Added:", count("addedKeys")),
      ("Updated:", count("updatedKeys")),
      ("Unchanged:", count("unchangedKeys")),
      ("Deleted:", count("deletedKeys")),
    ]);
    let files = keys(&data, "fileKeys");
    if !files.is_empty() {
      output::print_warning(&format!(
        "{} file secret(s): {}. An updated one is a plain value now.",
        if dry_run {
          "This import would change or delete"
        } else {
          "This import changed or deleted"
        },
        files.join(", ")
      ));
    }
  }
  Ok(0)
}
use super::ImportArgs;
