use crate::{
  cli::{
    client::{self, ApiClient, CliCancelled},
    commands::environment::resolve_environment,
    environment_target::{self, EnvironmentTarget},
    local_config::{self, EnvironmentSelection, ResolvedServer, ServerSource},
    output,
    project_config::{self, ProjectSettings},
    prompt, secret_format, trust,
  },
  constants::{api, errors::AUTHORIZATION_DENIED},
  models::SecretInput,
  services::authx::Level,
};
use anyhow::{Context, Result, bail};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
  fs,
  io::{self, ErrorKind, IsTerminal},
  path::{Path, PathBuf},
};

const ENV_FILE: &str = ".env";
const PROJECT_NOT_FOUND: &str = "PROJECT_NOT_FOUND";
const ENVIRONMENT_NOT_FOUND: &str = "ENVIRONMENT_NOT_FOUND";

pub(crate) async fn execute(
  server: &ResolvedServer,
  args: super::InitArgs,
  json_output: bool,
) -> Result<i32> {
  match (args.target, args.from) {
    (Some(target), Some(from)) => explicit(server, target, from, args.format, json_output).await,
    (Some(target), None) if json_output || !io::stdin().is_terminal() => {
      link_only(server, target, json_output).await
    }
    (target, None) => interactive(server, target, args.format, json_output).await,
    // clap enforces this already. Said again so the match needs no
    // assumption about the argument definitions.
    (None, Some(_)) => bail!("--from needs PROJECT_NAME/ENVIRONMENT_NAME"),
  }
}

async fn explicit(
  server: &ResolvedServer,
  target: EnvironmentTarget,
  from: PathBuf,
  format: Option<secret_format::SecretFormat>,
  json_output: bool,
) -> Result<i32> {
  let (project, environment) = target.into_parts();
  let format = secret_format::SecretFormat::for_input(&from, format)?;
  let api = client::human_client(server).await?;
  let entries = secret_format::read(&from, Some(format))?;
  let mut data = initialize(&api, &project, &environment, &entries).await?;
  let link = link_created(server, &project, &environment, json_output);
  if json_output {
    data["projectFile"] = json!(link.project_file());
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
  link.warn();
  Ok(0)
}

/// The part of an environment `init` reads.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FoundEnvironment {
  id: String,
  project_id: String,
  project_name: String,
  secret_count: u64,
}

/// What `init` prints with `--json` after linking an existing environment.
/// The keys match the ones `--from` prints.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LinkedOutput {
  project: LinkedProject,
  environment_id: String,
  secret_count: u64,
  project_file: PathBuf,
}

#[derive(Serialize)]
struct LinkedProject {
  id: String,
  name: String,
}

/// `init PROJECT/ENVIRONMENT` with nobody to ask. It only links, so a
/// mistyped name in a script can't create a project.
async fn link_only(
  server: &ResolvedServer,
  target: EnvironmentTarget,
  json_output: bool,
) -> Result<i32> {
  let (project, environment) = target.into_parts();
  let api = client::human_client(server).await?;
  let Some(found) = find_environment(&api, &project, &environment).await? else {
    bail!(
      "{project}/{environment} doesn't exist, or you can't open it. Add an environment with `dopbase env create {project}/{environment}`, or pass --from to create a new project from a file"
    );
  };
  match link_folder(server, &project, &environment, json_output, OnCancel::Stop)? {
    Link::Linked(project_file) => {
      if json_output {
        output::print_json(&serde_json::to_value(LinkedOutput {
          project: LinkedProject {
            id: found.project_id,
            name: found.project_name,
          },
          environment_id: found.id,
          secret_count: found.secret_count,
          project_file,
        })?)?;
      }
      Ok(0)
    }
    // Linking was the whole job, so a script has to see that it didn't happen.
    Link::NotLinked(message) => bail!(message),
  }
}

/// The environment, or `None` when it's missing or hidden from you. The
/// server answers both the same way.
async fn find_environment(
  api: &ApiClient,
  project: &str,
  environment: &str,
) -> Result<Option<FoundEnvironment>> {
  match resolve_environment(api, &format!("{project}/{environment}")).await {
    Ok(data) => serde_json::from_value(data)
      .map(Some)
      .context("unexpected environment response"),
    Err(error) if client::coded_message(&error, ENVIRONMENT_NOT_FOUND).is_some() => Ok(None),
    Err(error) => Err(error),
  }
}

/// The part of a project `init` reads.
#[derive(Deserialize)]
struct FoundProject {
  /// What you may do to the project itself. Servers before 0.2.0 leave it
  /// out.
  level: Option<Level>,
}

impl FoundProject {
  /// Whether to offer you a new environment in it. Without a level only the
  /// server knows, so you get the question.
  fn may_add_environment(&self) -> bool {
    self
      .level
      .is_none_or(|level| level >= Level::ProjectManager)
  }
}

/// The project, or `None` when it's missing or hidden from you.
async fn find_project(
  api: &ApiClient,
  project: &str,
) -> Result<Option<FoundProject>> {
  match api
    .request(Method::GET, &api::projects::item(project), None)
    .await
  {
    Ok(data) => serde_json::from_value(data)
      .map(Some)
      .context("unexpected project response"),
    Err(error) if client::coded_message(&error, PROJECT_NOT_FOUND).is_some() => Ok(None),
    Err(error) => Err(error),
  }
}

/// How the environment you named got ready to link.
enum Prepared {
  /// It was on the server already.
  Found,
  /// `init` created it. `imported` is what `.env` had when it was read, if
  /// you imported it.
  Created { imported: Option<Vec<u8>> },
  /// You said no to creating it.
  Declined,
  /// You can't open or create it. The message says why.
  Unavailable(String),
}

async fn interactive(
  server: &ResolvedServer,
  target: Option<EnvironmentTarget>,
  format: Option<secret_format::SecretFormat>,
  json_output: bool,
) -> Result<i32> {
  if json_output {
    bail!(
      "interactive init does not support --json. Pass PROJECT_NAME/ENVIRONMENT_NAME for machine-readable output"
    );
  }
  if format.is_some() {
    // clap enforces this already.
    bail!("--format needs --from");
  }
  if !io::stdin().is_terminal() {
    bail!(
      "interactive init requires a terminal. Pass PROJECT_NAME/ENVIRONMENT_NAME to link this folder, with --from to create the project from a file"
    );
  }

  ApiClient::new(server, None)?.health().await?;
  let api_client = client::human_client(server).await?;
  let mut argument = target.map(EnvironmentTarget::into_parts);
  let named_in_argument = argument.is_some();
  let (project, environment, created, imported) = loop {
    let (project, environment) = match argument.take() {
      Some(target) => target,
      None => ask_target()?,
    };
    match prepare(&api_client, &project, &environment).await? {
      Prepared::Found => break (project, environment, false, None),
      Prepared::Created { imported } => break (project, environment, true, imported),
      Prepared::Declined if named_in_argument => return Err(CliCancelled::Confirmation.into()),
      Prepared::Declined => {}
      Prepared::Unavailable(message) => {
        if named_in_argument {
          bail!(message);
        }
        output::print_warning(&message);
      }
    }
  };

  let link = if created {
    link_created(server, &project, &environment, false)
  } else {
    link_folder(server, &project, &environment, false, OnCancel::Stop)?
  };
  link.warn();
  let target = format!("{project}/{environment}");
  let linked = link.project_file().is_some();
  let dopbase = if linked {
    "dopbase".to_owned()
  } else {
    unlinked_command(server)
  };
  if let Some(source) = imported {
    offer_env_cleanup(&source)?;
  } else if matches!(read_env_file(), Ok(Some(_))) {
    // Names the environment even in a linked folder: DOPBASE_ENV or a
    // `branches` entry could send a bare import somewhere else.
    output::print_text(&format!(
      "\n.env wasn't imported. To add it, preview it first:\n\n  {dopbase} import {target} .env --dry-run"
    ));
  }
  let run = if linked && bare_command_uses(server, &target) {
    format!("{dopbase} run -- <your-command>")
  } else {
    format!("{dopbase} run {target} -- <your-command>")
  };
  output::print_text(&format!("\nRun your application with:\n\n  {run}"));
  Ok(0)
}

/// How a command in a folder without a link starts. With `--server`, the next
/// one would otherwise go back to the server this folder or computer uses.
fn unlinked_command(server: &ResolvedServer) -> String {
  match server.source {
    ServerSource::Argument => format!("dopbase --server {}", server.url),
    _ => "dopbase".to_owned(),
  }
}

/// Whether a command that names no environment uses `target` in this folder,
/// now that it's linked. Warns when it doesn't: `DOPBASE_ENV` and a
/// `branches` entry both win over the link.
fn bare_command_uses(
  server: &ResolvedServer,
  target: &str,
) -> bool {
  match bare_environment(server) {
    Ok(selection) if selection.reference == target => true,
    Ok(selection) => {
      output::print_warning(&format!(
        "Commands here use {} (from {}) unless you name an environment.",
        selection.reference, selection.origin
      ));
      false
    }
    Err(error) => {
      output::print_warning(&format!(
        "Commands here need you to name an environment: {error:#}."
      ));
      false
    }
  }
}

/// The environment a command in this folder uses when it names none, with
/// the project file as it is now.
fn bare_environment(server: &ResolvedServer) -> Result<EnvironmentSelection> {
  let folder = std::env::current_dir().context("could not read the current folder")?;
  ResolvedServer {
    url: server.url.clone(),
    source: server.source,
    config_path: server.config_path.clone(),
    config: server.config.clone(),
    project_file: project_config::find(&folder, &server.config_path)?,
  }
  .environment(None)
}

/// Asks until the answer has the shape of a project and an environment.
fn ask_target() -> Result<(String, String)> {
  loop {
    let raw = prompt::text(
      "Project/environment (for example payment-service/local):",
      CliCancelled::Confirmation,
    )?;
    match validate_interactive_target(raw.trim()) {
      Ok(target) => return Ok(target),
      Err(error) => output::print_warning(&error),
    }
  }
}

/// Finds `project/environment`, or creates what's missing once you agree.
async fn prepare(
  api: &ApiClient,
  project: &str,
  environment: &str,
) -> Result<Prepared> {
  if find_environment(api, project, environment).await?.is_some() {
    return Ok(Prepared::Found);
  }
  match find_project(api, project).await? {
    Some(found) if found.may_add_environment() => add_environment(api, project, environment).await,
    // The server answers the same for an environment that is hidden from you.
    Some(_) => Ok(Prepared::Unavailable(format!(
      "{project}/{environment} doesn't exist, or you can't open it. Ask a project manager."
    ))),
    None => create_project(api, project, environment).await,
  }
}

async fn add_environment(
  api: &ApiClient,
  project: &str,
  environment: &str,
) -> Result<Prepared> {
  if !prompt::choice(
    &format!("{project} has no environment {environment}. Create it?"),
    false,
    CliCancelled::Confirmation,
  )? {
    return Ok(Prepared::Declined);
  }
  api
    .request(
      Method::POST,
      &api::projects::environments(project),
      Some(json!({ "name": environment })),
    )
    .await?;
  output::print_success(&format!("✓ Created {project}/{environment}."));
  Ok(Prepared::Created { imported: None })
}

/// Creates the project, its first environment and what you import from
/// `.env` in one request, so a failure leaves nothing behind.
async fn create_project(
  api: &ApiClient,
  project: &str,
  environment: &str,
) -> Result<Prepared> {
  if !prompt::choice(
    &format!("You have no project named {project}. Create {project}/{environment}?"),
    false,
    CliCancelled::Confirmation,
  )? {
    return Ok(Prepared::Declined);
  }
  let import = match offer_env_import()? {
    EnvChoice::Import(import) => Some(import),
    EnvChoice::Skip => None,
    EnvChoice::Stop => return Ok(Prepared::Declined),
  };
  let entries = import
    .as_ref()
    .map_or(&[][..], |import| import.entries.as_slice());
  match initialize(api, project, environment, entries).await {
    Ok(_) => {}
    // The lookup didn't find this name, so it belongs to a project you
    // can't open.
    Err(error) if client::is_conflict_error(&error) => {
      return Ok(Prepared::Unavailable(format!(
        "Project {project} already exists, but you can't open it. Ask a project manager for access, or use a different name."
      )));
    }
    // The server checks this before the name, so the project may exist. A
    // personal token is refused whatever your role is.
    Err(error) if client::coded_message(&error, AUTHORIZATION_DENIED).is_some() => {
      return Ok(Prepared::Unavailable(format!(
        "You can't open a project named {project}, and this login or token can't create one. Ask for access, or use a project you can open."
      )));
    }
    Err(error) => return Err(error),
  }
  let Some(import) = import else {
    output::print_success(&format!("✓ Created {project}/{environment}."));
    return Ok(Prepared::Created { imported: None });
  };
  let imported = import.entries.len();
  output::print_success(&format!(
    "✓ Imported {imported} {} into {project}/{environment}.",
    if imported == 1 {
      "variable"
    } else {
      "variables"
    }
  ));
  output::print_success("✓ Secrets encrypted.");
  Ok(Prepared::Created {
    imported: Some(import.source),
  })
}

struct EnvImport {
  source: Vec<u8>,
  entries: Vec<SecretInput>,
}

/// What a new project does with `./.env`.
enum EnvChoice {
  Import(EnvImport),
  /// There is nothing to import, or you said no.
  Skip,
  /// It can't be read as a list of variables, and you'd rather fix it than
  /// create the project without it.
  Stop,
}

/// Shows what `./.env` holds and asks whether to import it.
fn offer_env_import() -> Result<EnvChoice> {
  let Some(source) = read_env_file()? else {
    return Ok(EnvChoice::Skip);
  };
  let entries = match parse_env_file(&source) {
    Ok(entries) => entries,
    Err(error) => {
      output::print_warning(&format!(".env can't be imported: {error:#}"));
      let skip = prompt::choice("Create it without .env?", false, CliCancelled::Confirmation)?;
      return Ok(if skip {
        EnvChoice::Skip
      } else {
        EnvChoice::Stop
      });
    }
  };
  let (sensitive, non_sensitive) = classify_entries(&entries);

  output::print_text(".env found");
  output::print_text("");
  output::print_text(&render_detection_summary(
    entries.len(),
    sensitive,
    non_sensitive,
  ));
  output::print_text("");
  let import = prompt::choice("Import into Dopbase?", false, CliCancelled::Confirmation)?;
  Ok(if import {
    EnvChoice::Import(EnvImport { source, entries })
  } else {
    EnvChoice::Skip
  })
}

fn parse_env_file(source: &[u8]) -> Result<Vec<SecretInput>> {
  let text = std::str::from_utf8(source).context("it isn't valid UTF-8 text")?;
  secret_format::parse(text, secret_format::SecretFormat::Dotenv)
}

/// `./.env`, or `None` when it's missing, isn't a file or holds only blank
/// lines and comments. A folder with that name is often a Python virtual
/// environment.
fn read_env_file() -> Result<Option<Vec<u8>>> {
  if fs::metadata(ENV_FILE).is_ok_and(|found| !found.is_file()) {
    return Ok(None);
  }
  let source = match fs::read(ENV_FILE) {
    Ok(source) => source,
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
    Err(error) => {
      return Err(error).context("could not read .env in the current directory");
    }
  };
  let blank = source
    .split(|byte| *byte == b'\n')
    .map(<[u8]>::trim_ascii)
    .all(|line| line.is_empty() || line.starts_with(b"#"));
  Ok((!blank).then_some(source))
}

fn offer_env_cleanup(source: &[u8]) -> Result<()> {
  if !OnCancel::TakeNo.ask("Delete .env now?", true)? {
    output::print_warning(".env was kept. Do not commit it.");
    return Ok(());
  }
  match remove_env_if_unchanged(Path::new(ENV_FILE), source)? {
    EnvCleanup::Deleted => output::print_success("✓ .env deleted."),
    EnvCleanup::Missing => output::print_warning(".env was already removed."),
    EnvCleanup::Changed => output::print_warning(
      "Import succeeded, but .env changed after it was read and was not deleted.",
    ),
  }
  Ok(())
}

/// What cancelling a question does.
#[derive(Clone, Copy)]
enum OnCancel {
  /// Nothing was created, so `init` ends there.
  Stop,
  /// The server has changed already. The answer counts as No, so `init`
  /// still says what it did and what to run next.
  TakeNo,
}

impl OnCancel {
  fn ask(
    self,
    question: &str,
    default: bool,
  ) -> Result<bool> {
    match prompt::choice(question, default, CliCancelled::Confirmation) {
      Err(error) if matches!(self, Self::TakeNo) && error.is::<CliCancelled>() => Ok(false),
      answer => answer,
    }
  }
}

/// What [`link_folder`] did.
enum Link {
  /// The project file at this path links the folder.
  Linked(PathBuf),
  /// The folder isn't linked. The message says why and what to do.
  NotLinked(String),
}

impl Link {
  fn project_file(&self) -> Option<&Path> {
    match self {
      Self::Linked(path) => Some(path),
      Self::NotLinked(_) => None,
    }
  }

  fn warn(&self) {
    if let Self::NotLinked(message) = self {
      output::print_warning(message);
    }
  }
}

/// [`link_folder`] for an environment `init` just created. A failure here
/// can't undo that, so it comes back as a message and the caller can still
/// print what was created.
fn link_created(
  server: &ResolvedServer,
  project: &str,
  environment: &str,
  json_output: bool,
) -> Link {
  link_folder(server, project, environment, json_output, OnCancel::TakeNo).unwrap_or_else(|error| {
    Link::NotLinked(format!(
      "{project}/{environment} was created, but this folder isn't linked: {error:#}. Fix that, then run `{} init {project}/{environment}` here.",
      unlinked_command(server)
    ))
  })
}

/// Writes `dopbase.json` in the current folder so later commands here pick
/// this server, project and environment. A project file already here that
/// says the same stays as it is, with any `branches` it has. A different one
/// is replaced only when you say so, and never without a terminal. `--json`
/// never asks. It reports the path in its document, so nothing else goes to
/// standard output.
fn link_folder(
  server: &ResolvedServer,
  project: &str,
  environment: &str,
  json_output: bool,
  on_cancel: OnCancel,
) -> Result<Link> {
  // The same name later commands find the folder under, so the path this
  // reports matches theirs.
  let folder = project_config::canonical(
    &std::env::current_dir().context("could not read the current folder")?,
  );
  if let Some(file) = &server.project_file
    && file.folder == folder
    && links_to(&file.settings, server, project, environment)
  {
    trust::remember(server)?;
    if !json_output {
      output::print_success(&format!(
        "✓ This folder is already linked to {project}/{environment} in {}.",
        file.path.display()
      ));
    }
    return Ok(Link::Linked(file.path.clone()));
  }
  let text = project_config::render_json(&server.url, project, environment)?;
  let path = folder.join(project_config::PROJECT_FILE_JSON);
  let existing = project_config::file_in(&folder);
  if let Some(existing) = &existing {
    let mut replaced = existing.display().to_string();
    if *existing != path && path.is_file() {
      replaced = format!("{replaced} and {}", path.display());
    }
    let replace = !json_output
      && io::stdin().is_terminal()
      && on_cancel.ask(&format!("Replace {replaced} to link this folder?"), false)?;
    if !replace {
      // Next to a `dopbase.toml`, a `dopbase.json` is ignored, so the link
      // has to go into the file that's there.
      let by_hand = if *existing == path {
        format!("put this in it:\n{text}")
      } else {
        let keys = project_config::render_toml(&server.url, project, environment)?;
        format!("set these keys at the top of it:\n{keys}")
      };
      return Ok(Link::NotLinked(format!(
        "Left {} as it is. To link this folder, {by_hand}",
        existing.display()
      )));
    }
  }
  fs::write(&path, &text).with_context(|| format!("failed to write {}", path.display()))?;
  // Removed only now, so a failed write leaves the folder with the link it had.
  if let Some(existing) = existing.filter(|existing| *existing != path) {
    fs::remove_file(&existing).with_context(|| {
      format!(
        "could not remove {}, so commands here still use it and not the new {}",
        existing.display(),
        path.display()
      )
    })?;
  }
  // You picked this server to run init against, so the project file naming
  // it shouldn't ask you to trust it on the next command here.
  trust::remember(server)?;
  if !json_output {
    output::print_success(&format!(
      "✓ Linked this folder in {}. Commit it so others use the same server and environment.",
      path.display()
    ));
  }
  Ok(Link::Linked(path))
}

fn links_to(
  settings: &ProjectSettings,
  server: &ResolvedServer,
  project: &str,
  environment: &str,
) -> bool {
  let same_server = match settings.server.as_deref() {
    Some(url) => local_config::normalize(url).is_ok_and(|url| url == server.url),
    // A file that names no server leaves it to the one saved on this
    // computer, not to a `--server` that lasts for one command.
    None => server.uses_saved_server(),
  };
  same_server
    && settings.project.as_deref() == Some(project)
    && settings.environment.as_deref() == Some(environment)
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
pub fn validate_interactive_target(raw: &str) -> std::result::Result<(String, String), String> {
  environment_target::parse_init(raw)
    .map(EnvironmentTarget::into_parts)
    .map_err(|error| sentence(&error))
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
