use crate::{
  cli::{
    client::{self, ApiClient, CliCancelled},
    environment_target,
    local_config::ResolvedServer,
    output, project_config, prompt, secret_format, trust,
  },
  constants::api,
  models::SecretInput,
};
use anyhow::{Context, Result, bail};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
  collections::HashSet,
  fs,
  io::{self, ErrorKind, IsTerminal},
  path::Path,
};

pub(crate) async fn execute(
  server: &ResolvedServer,
  args: super::InitArgs,
  json_output: bool,
) -> Result<i32> {
  match (args.target, args.from) {
    (Some(target), Some(from)) => explicit(server, target, from, args.format, json_output).await,
    (None, None) => interactive(server, args.format, json_output).await,
    // clap enforces this already. Said again so the match needs no
    // assumption about the argument definitions.
    _ => bail!("pass PROJECT_NAME/ENVIRONMENT_NAME and --from together"),
  }
}

async fn explicit(
  server: &ResolvedServer,
  target: environment_target::EnvironmentTarget,
  from: std::path::PathBuf,
  format: Option<secret_format::SecretFormat>,
  json_output: bool,
) -> Result<i32> {
  let (project, environment) = target.into_parts();
  let format = secret_format::SecretFormat::for_input(&from, format)?;
  let api = client::human_client(server).await?;
  let entries = secret_format::read(&from, Some(format))?;
  let mut data = initialize(&api, &project, &environment, &entries).await?;
  let linked = link_folder(server, &project, &environment, json_output)?;
  if json_output {
    data["projectFile"] = json!(linked);
    output::print_json(&data)?;
  } else {
    let created_project = data.get("project").unwrap_or(&Value::Null);
    output::print_success(&format!("Initialized {project}/{environment}."));
    output::print_fields(&[
      ("Project ID:", output::string(created_project, "id")),
      ("Environment ID:", output::string(&data, "environmentId")),
      (
        "Secrets:",
        data
          .get("secretCount")
          .and_then(Value::as_u64)
          .unwrap_or_default()
          .to_string(),
      ),
    ]);
  }
  Ok(0)
}

async fn interactive(
  server: &ResolvedServer,
  format: Option<secret_format::SecretFormat>,
  json_output: bool,
) -> Result<i32> {
  if json_output {
    bail!(
      "interactive init does not support --json. Pass PROJECT_NAME/ENVIRONMENT_NAME and --from for machine-readable output"
    );
  }
  if format.is_some() {
    // clap enforces this already.
    bail!("--format needs --from");
  }
  if !io::stdin().is_terminal() {
    bail!(
      "interactive init requires a terminal. Pass PROJECT_NAME/ENVIRONMENT_NAME and --from for non-interactive use"
    );
  }

  ApiClient::new(server, None)?.health().await?;
  let api_client = client::human_client(server).await?;
  let path = Path::new(".env");
  let source = fs::read(path).context("could not read .env in the current directory")?;
  let text = std::str::from_utf8(&source).context(".env must contain valid UTF-8 text")?;
  let entries = secret_format::parse(text, secret_format::SecretFormat::Dotenv)?;
  let (sensitive, non_sensitive) = classify_entries(&entries);

  output::print_text(".env found");
  output::print_text("");
  output::print_text(&render_detection_summary(
    entries.len(),
    sensitive,
    non_sensitive,
  ));
  output::print_text("");
  if !prompt::choice("Import into Dopbase?", false, CliCancelled::Confirmation)? {
    output::print_text("Import cancelled.");
    return Ok(0);
  }

  let projects = api_client
    .request(Method::GET, api::projects::COLLECTION, None)
    .await?;
  let mut existing = project_names(&projects);
  let (project, environment, data) = loop {
    let raw = prompt::text(
      "Project/environment (for example payment-service/local):",
      CliCancelled::Confirmation,
    )?;
    let (project, environment) = match validate_interactive_target(raw.trim(), &existing) {
      Ok(target) => target,
      Err(error) => {
        output::print_warning(&error);
        continue;
      }
    };
    match initialize(&api_client, &project, &environment, &entries).await {
      Ok(data) => break (project, environment, data),
      Err(error) if client::is_conflict_error(&error) => {
        existing.insert(project.clone());
        output::print_warning(&format!(
          "Project {project} already exists. Enter a different project name."
        ));
      }
      Err(error) => return Err(error),
    }
  };

  let imported = data
    .get("secretCount")
    .and_then(Value::as_u64)
    .unwrap_or(entries.len() as u64);
  output::print_success(&format!(
    "✓ Imported {imported} {} into {project}/{environment}.",
    if imported == 1 {
      "variable"
    } else {
      "variables"
    }
  ));
  output::print_success("✓ Secrets encrypted.");
  let linked = link_folder(server, &project, &environment, false)?;

  if prompt::choice("Delete .env now?", true, CliCancelled::Confirmation)? {
    match remove_env_if_unchanged(path, &source)? {
      EnvCleanup::Deleted => output::print_success("✓ .env deleted."),
      EnvCleanup::Missing => output::print_warning(".env was already removed."),
      EnvCleanup::Changed => output::print_warning(
        "Import succeeded, but .env changed after it was read and was not deleted.",
      ),
    }
  } else {
    output::print_warning(".env was kept. Do not commit it.");
  }

  let run = if linked.is_some() {
    "dopbase run -- <your-command>".to_owned()
  } else {
    format!("dopbase run {project}/{environment} -- <your-command>")
  };
  output::print_text(&format!("\nRun your application with:\n\n  {run}"));
  Ok(0)
}

/// Writes `dopbase.json` in the current folder so later commands here pick
/// this server, project and environment. A project file already here is
/// replaced only when you say so; without a terminal it stays, and the
/// warning shows what to put in it. `--json` reports the path in its
/// document, so nothing else goes to standard output.
fn link_folder(
  server: &ResolvedServer,
  project: &str,
  environment: &str,
  json_output: bool,
) -> Result<Option<std::path::PathBuf>> {
  // The same name later commands find the folder under, so the path this
  // reports matches theirs.
  let folder = project_config::canonical(
    &std::env::current_dir().context("could not read the current folder")?,
  );
  let text = project_config::render_json(&server.url, project, environment)?;
  let path = folder.join(project_config::PROJECT_FILE_JSON);
  if let Some(existing) = project_config::file_in(&folder) {
    let replace = io::stdin().is_terminal()
      && prompt::choice(
        &format!("Replace {} to link this folder?", existing.display()),
        false,
        CliCancelled::Confirmation,
      )?;
    if !replace {
      output::print_warning(&format!(
        "Left {} as it is. To link this folder, put this in {}:\n{text}",
        existing.display(),
        path.display()
      ));
      return Ok(None);
    }
    if existing != path {
      fs::remove_file(&existing)
        .with_context(|| format!("failed to remove {}", existing.display()))?;
    }
  }
  fs::write(&path, &text).with_context(|| format!("failed to write {}", path.display()))?;
  // You picked this server to run init against, so the project file naming
  // it shouldn't ask you to trust it on the next command here.
  trust::remember(server)?;
  if json_output {
    return Ok(Some(path));
  }
  output::print_success(&format!(
    "✓ Linked this folder in {}. Commit it so others use the same server and environment.",
    path.display()
  ));
  Ok(Some(path))
}

async fn initialize(
  api_client: &ApiClient,
  project: &str,
  environment: &str,
  entries: &[SecretInput],
) -> Result<Value> {
  api_client
    .request(
      Method::POST,
      api::projects::INIT,
      Some(json!({
        "projectName": project,
        "environmentName": environment,
        "entries": entries,
      })),
    )
    .await
}

fn project_names(projects: &Value) -> HashSet<String> {
  projects
    .as_array()
    .into_iter()
    .flatten()
    .filter_map(|project| project.get("name").and_then(Value::as_str))
    .map(str::to_owned)
    .collect()
}

fn sentence(message: &str) -> String {
  let mut message = message.to_owned();
  if let Some(first) = message.get_mut(0..1) {
    first.make_ascii_uppercase();
  }
  if !message.ends_with('.') {
    message.push('.');
  }
  message
}

#[doc(hidden)]
pub fn validate_interactive_target(
  raw: &str,
  existing: &HashSet<String>,
) -> std::result::Result<(String, String), String> {
  let target = environment_target::parse_init(raw).map_err(|error| sentence(&error))?;
  let (project, environment) = target.into_parts();
  if existing.contains(&project) {
    return Err(format!(
      "Project {project} already exists. Enter a different project name."
    ));
  }
  Ok((project, environment))
}

#[doc(hidden)]
pub fn classify_entries(entries: &[SecretInput]) -> (usize, usize) {
  let sensitive = entries
    .iter()
    .filter(|entry| is_sensitive_key(&entry.key))
    .count();
  (sensitive, entries.len() - sensitive)
}

fn is_sensitive_key(key: &str) -> bool {
  const WORDS: &[&str] = &[
    "SECRET",
    "TOKEN",
    "PASSWORD",
    "PASSWD",
    "PWD",
    "CREDENTIAL",
    "CREDENTIALS",
  ];
  const COMPOUNDS: &[&str] = &[
    "API_KEY",
    "ACCESS_KEY",
    "PRIVATE_KEY",
    "CLIENT_SECRET",
    "DATABASE_URL",
    "DB_URL",
    "CONNECTION_STRING",
    "AUTH_KEY",
    "AUTH_TOKEN",
  ];
  let normalized = key.to_ascii_uppercase();
  let words = normalized
    .split(|character: char| !character.is_ascii_alphanumeric())
    .collect::<Vec<_>>();
  WORDS.iter().any(|marker| words.contains(marker))
    || COMPOUNDS.iter().any(|marker| normalized.contains(marker))
}

#[doc(hidden)]
pub fn render_detection_summary(
  total: usize,
  sensitive: usize,
  non_sensitive: usize,
) -> String {
  format!(
    "{total} {} detected\n{sensitive} {} sensitive\n{non_sensitive} {} non-sensitive",
    if total == 1 { "variable" } else { "variables" },
    if sensitive == 1 { "appears" } else { "appear" },
    if non_sensitive == 1 {
      "appears"
    } else {
      "appear"
    },
  )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvCleanup {
  Deleted,
  Missing,
  Changed,
}

#[doc(hidden)]
pub fn remove_env_if_unchanged(
  path: &Path,
  expected: &[u8],
) -> Result<EnvCleanup> {
  let current = match fs::read(path) {
    Ok(current) => current,
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(EnvCleanup::Missing),
    Err(error) => {
      return Err(error).with_context(|| {
        format!(
          "import succeeded, but {} could not be checked",
          path.display()
        )
      });
    }
  };
  if current != expected {
    return Ok(EnvCleanup::Changed);
  }
  fs::remove_file(path).with_context(|| {
    format!(
      "import succeeded, but {} could not be deleted",
      path.display()
    )
  })?;
  Ok(EnvCleanup::Deleted)
}
