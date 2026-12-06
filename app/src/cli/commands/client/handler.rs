use crate::cli::{output, prompt};
use crate::{
  cli::{
    client::{self, ApiClient, Credential, CredentialSource},
    local_config::{self, ClientConfig},
  },
  config::{ServerConfig, ServerOverrides},
  constants::{
    api as api_paths,
    config::{DEFAULT_PUBLIC_URL, ENV_SERVER},
    tokens::{
      ADMIN_SESSION_PREFIX, AGENT_TOKEN_PREFIX, PERSONAL_TOKEN_PREFIX, RUNNER_TOKEN_PREFIX,
    },
  },
};
use anyhow::{Result, bail};
use reqwest::Method;
use serde_json::{Value, json};
use std::{env, path::Path, time::Duration};

pub(crate) async fn connect(
  value: &str,
  data_dir: Option<&Path>,
  json_output: bool,
) -> Result<()> {
  if env::var_os(ENV_SERVER).is_some() {
    bail!(
      "{ENV_SERVER} is set and would override the saved server. Unset {ENV_SERVER} before changing the active server"
    );
  }
  // The global setting only: a project file in this folder doesn't change
  // what `connect` saves.
  let current = local_config::resolve_in(None, data_dir, None)?;
  // The instance this machine runs from the same data directory. Its URL is
  // known without asking the network, so connecting to it does not need it
  // to be up.
  let server_config = ServerConfig::load(&ServerOverrides {
    data_dir: data_dir.map(Path::to_path_buf),
    ..ServerOverrides::default()
  })?;
  let default_url = local_config::normalize(DEFAULT_PUBLIC_URL)?;
  let target = if value == "local" {
    // With nothing saved the CLI already uses the default URL. When that
    // reaches this instance, `local` is where the CLI already is, even if
    // the public URL is spelled differently, so keep it instead of switching.
    if matches!(current.source, local_config::ServerSource::Default)
      && crate::cli::commands::connection_is_local(
        &current.url,
        &server_config.public_url,
        &server_config.bind_address,
      )
    {
      current.url.clone()
    } else {
      local_config::normalize(&server_config.public_url).unwrap_or_else(|_| default_url.clone())
    }
  } else {
    local_config::normalize_connect_target(value)?
  };
  let own_instance = value == "local" || is_own_instance(&target, &server_config);
  if target.starts_with("http://") {
    output::print_warning(&insecure_transport_warning(&target));
  }
  let prospective = local_config::ResolvedServer {
    url: target.clone(),
    source: local_config::ServerSource::Argument,
    config_path: current.config_path.clone(),
    config: current.config.clone(),
    project_file: None,
  };
  // Nothing listening at our own instance just means it is not started yet.
  // Anything that does answer must still be a compatible Dopbase server.
  let reachable = match ApiClient::new(&prospective, None)?.health().await {
    Ok(health) => {
      if health.get("product").and_then(Value::as_str) != Some("dopbase")
        || health.get("apiVersion").and_then(Value::as_str) != Some("v1")
      {
        bail!("the server is not a compatible Dopbase v1 server");
      }
      true
    }
    Err(error) if own_instance && client::is_unreachable_error(&error) => false,
    Err(error) => return Err(error),
  };
  // `local` on the default URL keeps the implicit default instead of saving it.
  let saved_url = (value != "local" || target != default_url).then(|| target.clone());

  if current.url == target {
    let config = ClientConfig {
      server: saved_url,
      ..current.config.clone()
    };
    local_config::write(&current.config_path, &config)?;
    print_connection_result(
      json_output,
      &ConnectionResult {
        previous_server: &current.url,
        server: &target,
        reachable,
        changed: false,
        default_environment_cleared: false,
        logged_in: crate::cli::session::is_saved(&prospective)?,
      },
    );
    return Ok(());
  }

  // Only a local server we are leaving blocks the switch. Connecting to it,
  // or moving between two other servers, is fine.
  let switching_away_from_local_server = crate::cli::commands::connection_is_local(
    &current.url,
    &server_config.public_url,
    &server_config.bind_address,
  );
  if switching_away_from_local_server
    && crate::server::InstanceLock::is_held(&server_config.database_url)?
  {
    let stop = match crate::server::legacy_background_pid(&server_config.data_dir) {
      Some(pid) => crate::server::legacy_background_hint(pid),
      None => "Stop it with Ctrl+C".to_owned(),
    };
    bail!(
      "{} is a Dopbase server running from {}. {stop} before you switch away from it, then run `dopbase client connect` again",
      current.url,
      server_config.data_dir.display()
    );
  }

  confirm_server_switch(&current.url, &target).await?;

  // Logins are saved per server, so the one for the server you leave stays
  // for when you come back. The default project and environment belong to
  // that server and go.
  let default_environment_cleared =
    current.config.environment.is_some() || current.config.project.is_some();
  let config = ClientConfig {
    server: saved_url,
    project: None,
    environment: None,
    ..current.config.clone()
  };
  local_config::write(&current.config_path, &config)?;
  print_connection_result(
    json_output,
    &ConnectionResult {
      previous_server: &current.url,
      server: &target,
      reachable,
      changed: true,
      default_environment_cleared,
      logged_in: crate::cli::session::is_saved(&prospective)?,
    },
  );
  Ok(())
}

/// Whether `target` is this machine's own instance: the data directory holds
/// a database, and the URL is its public URL or a loopback address on its
/// port.
fn is_own_instance(
  target: &str,
  server_config: &ServerConfig,
) -> bool {
  let has_database =
    crate::config::database_path(&server_config.database_url).is_ok_and(|path| path.is_file());
  has_database
    && crate::cli::commands::connection_is_local(
      target,
      &server_config.public_url,
      &server_config.bind_address,
    )
}

pub fn insecure_transport_warning(server: &str) -> String {
  format!(
    "Plain HTTP does not encrypt traffic to {server}. Credentials and secrets could be exposed. Use HTTPS whenever possible."
  )
}

async fn confirm_server_switch(
  current: &str,
  target: &str,
) -> Result<()> {
  eprintln!("Change active Dopbase server?\nCurrent: {current}\nNew:     {target}\n\nThis will:");
  eprintln!("- clear the saved default project and environment");
  eprintln!("Your login for each server stays saved.");
  prompt::confirm_with_cancel("Continue?", false, client::CliCancelled::ServerSwitch)
}

pub fn server_switch_confirmed(answer: &str) -> bool {
  matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

struct ConnectionResult<'a> {
  previous_server: &'a str,
  server: &'a str,
  /// False when nothing answered at our own instance, which was accepted
  /// because it simply has not been started.
  reachable: bool,
  changed: bool,
  default_environment_cleared: bool,
  /// Whether a login for the new server is already saved.
  logged_in: bool,
}

fn print_connection_result(
  json_output: bool,
  result: &ConnectionResult<'_>,
) {
  let server = result.server;
  let value = json!({
    "server": server,
    "previous_server": result.previous_server,
    "connected": true,
    "server_reachable": result.reachable,
    "changed": result.changed,
    "default_environment_cleared": result.default_environment_cleared,
    "logged_in": result.logged_in,
  });
  if json_output {
    output::print_json(&value).expect("serializing a JSON value cannot fail");
    return;
  }
  if result.changed {
    output::print_success(&format!("Connected to {server}."));
    output::print_fields(&[
      ("Previous server:", result.previous_server.to_owned()),
      (
        "Default environment cleared:",
        yes_no(result.default_environment_cleared).into(),
      ),
    ]);
  } else {
    output::print_text(&format!("Already connected to {server}."));
  }
  if !result.reachable {
    output::print_text(&format!(
      "No server is running at {server} yet. Start it with `dopbase server start`, then run `dopbase login`."
    ));
  } else if result.changed && !result.logged_in {
    output::print_text("Run `dopbase login` to authenticate with the new server.");
  }
}

fn yes_no(value: bool) -> &'static str {
  if value { "yes" } else { "no" }
}

pub(crate) async fn show_status(
  argument: Option<&str>,
  data_dir: Option<&Path>,
  json_output: bool,
) -> Result<()> {
  let server = local_config::resolve(argument, data_dir)?;
  // Status never asks to confirm a server, and never sends a token to one
  // that isn't confirmed.
  let credential = client::saved_credential(&server)?;
  let trusted = crate::cli::trust::is_trusted(&server)?;
  let connected = server_is_connected(&server).await;
  let mut identity = credential_identity(&credential);
  let role = if trusted && connected && has_account(identity) {
    Some(fetch_role(&server, &credential).await)
  } else {
    None
  };
  let role_name = match &role {
    Some(RoleLookup::Found { name, .. }) => Some(name.as_str()),
    _ => None,
  };
  // AI agent tokens now share the personal token prefix, so the server's
  // answer is what tells an agent apart: only an agent has an owner.
  let owner = match &role {
    Some(RoleLookup::Found { owner, .. }) => owner.clone(),
    _ => None,
  };
  if owner.is_some() && identity == "personal_token" {
    identity = "ai_agent";
  }
  let mut value = status_document(&server, &credential, connected, role_name);
  value["identity"] = json!(identity);
  if let Some(owner) = &owner {
    value["owner"] = json!(owner);
  }
  if json_output {
    output::print_json(&value)?;
  } else {
    let account = match &role {
      Some(RoleLookup::Found { account, .. }) => account.as_deref(),
      _ => None,
    };
    let email = match (&credential.email, credential.source, identity) {
      (Some(email), _, _) => email.as_str(),
      // An agent has a name, not an email; its name shows under Agent.
      (None, _, "ai_agent") => "none",
      (None, _, "personal_token") => account.unwrap_or("none"),
      (None, CredentialSource::EncryptedSession, "admin") => {
        "unknown (run dopbase login again to refresh)"
      }
      _ => "none",
    };
    let environment = server.default_environment().map_or_else(
      || "none (set with `dopbase env default <ENVIRONMENT_REF>`)".to_owned(),
      |selection| format!("{} (from {})", selection.reference, selection.origin),
    );
    let server_status = if connected {
      "connected (live)"
    } else {
      "offline (cache)"
    };
    let mut fields = vec![("Config file:", server.config_path.display().to_string())];
    if let Some(file) = &server.project_file {
      fields.push(("Project file:", file.path.display().to_string()));
    }
    fields.extend([
      ("Server:", server.url.clone()),
      ("Server status:", server_status.into()),
      ("Server source:", server.source.as_str().into()),
    ]);
    if let Some(global) = unused_global_server(&server) {
      fields.push(("Global server:", format!("{global} (not used here)")));
    }
    if !trusted {
      fields.push((
        "Trusted:",
        "no (run a command here in a terminal to confirm this server)".into(),
      ));
    }
    fields.extend([
      (
        "Authentication:",
        human_authentication(credential.source, identity).into(),
      ),
      ("Role:", human_role(identity, connected, role.as_ref())),
      ("Email:", email.into()),
    ]);
    if let Some(owner) = &owner {
      fields.push(("Agent:", account.unwrap_or("unknown").to_owned()));
      fields.push(("Owner:", owner.clone()));
    }
    if let Some(project) = server.project() {
      fields.push(("Project:", project.to_owned()));
    }
    fields.push(("Environment:", environment));
    output::print_fields(&fields);
  }
  Ok(())
}

enum RoleLookup {
  /// The role name, the account's email (an AI agent's name), and an AI
  /// agent's owner.
  Found {
    name: String,
    account: Option<String>,
    owner: Option<String>,
  },
  SessionExpired,
  Unavailable,
}

/// Runner tokens and missing or unrecognized credentials have no account
/// behind them to ask about.
fn has_account(identity: &str) -> bool {
  matches!(identity, "admin" | "human" | "personal_token" | "ai_agent")
}

/// Asks the server for the role of the account behind the credential, such
/// as `Member` or `Root`. The token prefix alone can't tell.
async fn fetch_role(
  server: &local_config::ResolvedServer,
  credential: &Credential,
) -> RoleLookup {
  let Ok(api) = client::ApiClient::new(server, credential.token.clone()) else {
    return RoleLookup::Unavailable;
  };
  let path = api_paths::users::access("me");
  let request = api.request(Method::GET, &path, None);
  match tokio::time::timeout(Duration::from_secs(3), request).await {
    Ok(Ok(data)) => match data.get("roleName").and_then(Value::as_str) {
      Some(name) if !name.is_empty() => {
        let text = |key: &str| data.get(key).and_then(Value::as_str).map(str::to_owned);
        RoleLookup::Found {
          name: name.to_owned(),
          account: text("email"),
          owner: text("ownerEmail"),
        }
      }
      _ => RoleLookup::Unavailable,
    },
    Ok(Err(error)) if client::is_authentication_error(&error) => RoleLookup::SessionExpired,
    _ => RoleLookup::Unavailable,
  }
}

async fn server_is_connected(server: &local_config::ResolvedServer) -> bool {
  let Ok(api) = client::ApiClient::new(server, None) else {
    return false;
  };
  matches!(
    tokio::time::timeout(Duration::from_secs(3), api.health()).await,
    Ok(Ok(_))
  )
}

pub(crate) async fn ensure_server_is_connected(
  server: &local_config::ResolvedServer,
  operation: &str,
) -> Result<()> {
  if !server_is_connected(server).await {
    bail!(
      "Cannot perform {operation}: Dopbase server at {} is not connected or offline (live status required).\n\
       Check that the server is running with `dopbase server start` and verify the server with `dopbase client status`.",
      server.url
    );
  }
  Ok(())
}

pub fn status_document(
  server: &local_config::ResolvedServer,
  credential: &Credential,
  connected: bool,
  role: Option<&str>,
) -> Value {
  let environment = server.default_environment();
  json!({
    "config_file": server.config_path,
    "project_file": server.project_file.as_ref().map(|file| &file.path),
    "server": server.url,
    "server_source": server.source.as_str(),
    "global_server": unused_global_server(server),
    "authentication": credential.source.as_str(),
    "identity": credential_identity(credential),
    "role": role,
    "email": credential.email,
    "project": server.project(),
    "environment": environment.as_ref().map(|selection| &selection.reference),
    "environment_source": environment.as_ref().map(|selection| selection.origin.to_string()),
    "server_status": if connected { "connected" } else { "offline" },
    "status_source": if connected { "live" } else { "cache" },
  })
}

/// The server the global file saves, when a project file or a variable
/// overrides it here.
fn unused_global_server(server: &local_config::ResolvedServer) -> Option<String> {
  let global = server.config.server.as_deref()?;
  let global = local_config::normalize(global).ok()?;
  (global != server.url).then_some(global)
}

fn credential_identity(credential: &Credential) -> &'static str {
  match credential.source {
    CredentialSource::Environment => match credential.token.as_deref() {
      Some(token) if token.starts_with(ADMIN_SESSION_PREFIX) => "human",
      Some(token) if token.starts_with(RUNNER_TOKEN_PREFIX) => "runner",
      Some(token) if token.starts_with(PERSONAL_TOKEN_PREFIX) => "personal_token",
      Some(token) if token.starts_with(AGENT_TOKEN_PREFIX) => "ai_agent",
      _ => "unknown",
    },
    CredentialSource::EncryptedSession | CredentialSource::FolderToken => {
      match credential.token.as_deref() {
        Some(token) if token.starts_with(RUNNER_TOKEN_PREFIX) => "runner",
        Some(token) if token.starts_with(PERSONAL_TOKEN_PREFIX) => "personal_token",
        Some(token) if token.starts_with(AGENT_TOKEN_PREFIX) => "ai_agent",
        _ => "admin",
      }
    }
    CredentialSource::None => "none",
  }
}

/// How the CLI signed in, and where the credential came from.
fn human_authentication(
  source: CredentialSource,
  identity: &str,
) -> &'static str {
  match (source, identity) {
    (CredentialSource::EncryptedSession, "admin") => "dopbase login (saved session)",
    (CredentialSource::FolderToken, "admin") => "dopbase login (saved for this folder)",
    (CredentialSource::FolderToken, "runner") => "runner token (saved for this folder)",
    (CredentialSource::FolderToken, "personal_token") => "personal token (saved for this folder)",
    (CredentialSource::FolderToken, "ai_agent") => "AI agent token (saved for this folder)",
    (CredentialSource::EncryptedSession, "runner") => "runner token (saved)",
    (CredentialSource::EncryptedSession, "personal_token") => "personal token (saved)",
    (CredentialSource::EncryptedSession, "ai_agent") => "AI agent token (saved)",
    (CredentialSource::Environment, "human") => "session token (DOPBASE_TOKEN)",
    (CredentialSource::Environment, "runner") => "runner token (DOPBASE_TOKEN)",
    (CredentialSource::Environment, "personal_token") => "personal token (DOPBASE_TOKEN)",
    (CredentialSource::Environment, "ai_agent") => "AI agent token (DOPBASE_TOKEN)",
    (CredentialSource::Environment, _) => "unrecognized token (DOPBASE_TOKEN)",
    _ => "none (run dopbase login)",
  }
}

fn human_role(
  identity: &str,
  connected: bool,
  role: Option<&RoleLookup>,
) -> String {
  match (identity, role) {
    ("none", _) => "none".into(),
    ("runner", _) => "none (runner tokens act for one environment, not a person)".into(),
    ("personal_token" | "ai_agent", Some(RoleLookup::Found { name, .. })) => {
      format!("{name} (the token may reach less, run dopbase access)")
    }
    (_, Some(RoleLookup::Found { name, .. })) => name.clone(),
    (_, Some(RoleLookup::SessionExpired)) => "unknown (run dopbase login again)".into(),
    _ if !connected => "unknown (server offline)".into(),
    _ => "unknown".into(),
  }
}
