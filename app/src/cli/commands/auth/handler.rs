use crate::cli::{
  client::{self, SaveTo},
  local_config::ResolvedServer,
  session::{self, Slot},
  trust,
};
use crate::cli::{output, prompt};
use crate::constants::{api, config::ENV_TOKEN, tokens::ADMIN_SESSION_PREFIX};
use anyhow::{Result, bail};
use reqwest::Method;
use serde_json::json;
use std::{
  env,
  io::{self, IsTerminal, Read},
  path::Path,
  time::Duration,
};

const LOGIN_WITH_ENV_TOKEN: &str = "DOPBASE_TOKEN is set, so Dopbase would ignore a saved login. \
Unset DOPBASE_TOKEN, then run dopbase login again.";
const LOGOUT_WITH_ENV_TOKEN: &str = "DOPBASE_TOKEN is set, so Dopbase signs in with that token, \
not a saved login. Unset DOPBASE_TOKEN to stop using it.";
/// Logout can't tell whether a saved token was already revoked, so these
/// notes only say how to revoke it, never that it still works.
const REVOKE_RUNNER_TOKEN: &str = "Revoke the runner token with dopbase token revoke \
or in the Admin UI when you no longer need it.";
const REVOKE_PERSONAL_TOKEN: &str = "Revoke the personal token with dopbase token personal \
revoke or in the Admin UI when you no longer need it.";
/// How long logout waits for the server before deleting the files anyway.
const LOGOUT_TIMEOUT: Duration = Duration::from_secs(10);

pub(crate) async fn login(
  server: &ResolvedServer,
  args: super::LoginArgs,
  json_output: bool,
) -> Result<i32> {
  // Checked before any prompt or stdin read: the token would hide whatever
  // this saves.
  if client::environment_token_set(env::var(ENV_TOKEN))? {
    bail!(LOGIN_WITH_ENV_TOKEN);
  }
  // A password or token typed here goes to the server, and a saved token
  // trusts it from then on.
  trust::ensure(server)?;
  let token = args.token;
  let destination = destination(server)?;
  let mut saved_kind = "runner token";
  if token {
    let token = read_token()?;
    if client::is_personal_token(&token) {
      saved_kind = "personal token";
    } else {
      client::validate_runner_token(&token)?;
    }
    client::save_to(server, destination, &token, None)?;
  } else if args.password {
    let _ = client::login(server, Some(destination)).await?;
  } else if args.browser || args.browser_open {
    let _ = client::browser_login(server, args.browser_open, Some(destination)).await?;
  } else {
    let _ = client::interactive_login(server, Some(destination)).await?;
  }
  let folder = server
    .project_file
    .as_ref()
    .filter(|_| destination == SaveTo::Folder)
    .map(|file| file.folder.display().to_string());
  let mut data = json!({
    "server": server.url,
    "authentication": match destination {
      SaveTo::Login => "encrypted_session",
      SaveTo::Folder => "folder_token",
    },
  });
  if let Some(folder) = &folder {
    data["folder"] = json!(folder);
  }
  if json_output {
    output::print_json(&data)?;
  } else {
    let message = match (token, folder.is_some()) {
      (true, true) => format!("Saved a {saved_kind} for this project."),
      (true, false) => format!("Saved a {saved_kind} for {}.", server.url),
      (false, true) => format!("Logged in to {} for this project.", server.url),
      (false, false) => format!("Logged in to {}.", server.url),
    };
    output::print_success(&message);
  }
  Ok(0)
}

/// Where a login is saved. Outside a project folder it is your login. In
/// one you choose, starting on the folder; without a terminal to ask, it
/// goes to the folder, the narrower of the two.
fn destination(server: &ResolvedServer) -> Result<SaveTo> {
  if server.project_file.is_none() {
    return Ok(SaveTo::Login);
  }
  if !io::stdin().is_terminal() {
    return Ok(SaveTo::Folder);
  }
  let choice = prompt::select(
    "Save this login for",
    vec![
      "this project only".to_owned(),
      format!("all projects on {} (global)", server.url),
    ],
    client::CliCancelled::Login,
  )?;
  Ok(if choice == 0 {
    SaveTo::Folder
  } else {
    SaveTo::Login
  })
}

fn read_token() -> Result<zeroize::Zeroizing<String>> {
  let token = if io::stdin().is_terminal() {
    prompt::password("Token:", false, client::CliCancelled::TokenInput)?
  } else {
    let mut piped = zeroize::Zeroizing::new(String::new());
    io::stdin().read_to_string(&mut piped)?;
    zeroize::Zeroizing::new(piped.trim().to_owned())
  };
  if token.is_empty() {
    bail!("The token cannot be empty.");
  }
  Ok(token)
}

/// What logging out did to the saved login on the server.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ServerSession {
  Revoked,
  AlreadyEnded,
  /// The server didn't confirm, so the session may still be valid there.
  NotReached,
  /// The saved login is damaged, so its session couldn't be ended.
  Unreadable,
  /// Nothing to end: no saved login, or a saved runner or personal token,
  /// which logging out doesn't revoke.
  NotApplicable,
}

impl ServerSession {
  fn as_str(self) -> &'static str {
    match self {
      Self::Revoked => "revoked",
      Self::AlreadyEnded => "already_ended",
      Self::NotReached => "not_reached",
      Self::Unreadable => "unreadable",
      Self::NotApplicable => "not_applicable",
    }
  }
}

/// The flags this logout was given, so the suggested command reaches the
/// same saved login.
pub(crate) struct LogoutFlags<'a> {
  pub server: Option<&'a str>,
  pub data_dir: Option<&'a Path>,
}

pub(crate) async fn logout(
  server: &ResolvedServer,
  flags: LogoutFlags<'_>,
  json_output: bool,
) -> Result<i32> {
  // Refuse before touching anything: the token keeps signing every command
  // in, whatever happens to the saved login.
  if client::environment_token_set(env::var(ENV_TOKEN))? {
    let mut message = LOGOUT_WITH_ENV_TOKEN.to_owned();
    if session::is_saved(server)? {
      message.push_str("\nA saved login also exists. To remove it, run: ");
      message.push_str(&logout_without_token(&flags));
    }
    bail!(message);
  }
  // In a project folder with a token of its own, that token goes first.
  // Your login for the server stays until you log out again.
  let folder = match &server.project_file {
    Some(file) if session::is_slot_saved(server, Slot::Folder(&file.folder))? => {
      Some(file.folder.as_path())
    }
    _ => None,
  };
  let slot = folder.map_or(Slot::Login, Slot::Folder);
  // A saved token other than a session isn't ended by logging out.
  let mut revoke_note = None;
  let loaded = session::load_slot(server, slot);
  // One that can't be read is still there to remove.
  let had_login = !matches!(loaded, Ok(None));
  let (server_session, problem) = match loaded {
    Ok(Some(saved)) if saved.token.starts_with(ADMIN_SESSION_PREFIX) => {
      end_server_session(server, saved.token).await
    }
    Ok(Some(saved)) => {
      revoke_note = Some(if client::is_personal_token(&saved.token) {
        REVOKE_PERSONAL_TOKEN
      } else {
        REVOKE_RUNNER_TOKEN
      });
      (ServerSession::NotApplicable, None)
    }
    Ok(None) => (ServerSession::NotApplicable, None),
    Err(_) => (
      ServerSession::Unreadable,
      Some("the saved login could not be read".to_owned()),
    ),
  };
  session::remove_slot(server, slot)?;
  let credential = client::saved_credential(server)?;
  let mut data = json!({
    "server": server.url,
    "authentication": credential.source.as_str(),
    "server_session": server_session.as_str(),
    "removed": had_login.then_some(if folder.is_some() { "folder_token" } else { "encrypted_session" }),
  });
  if let Some(folder) = folder {
    data["folder"] = json!(folder.display().to_string());
  }
  if json_output {
    output::print_json(&data)?;
    return Ok(0);
  }
  let url = &server.url;
  let message = match (folder, server_session) {
    (Some(_), _) => "Removed this project's token.".to_owned(),
    (None, ServerSession::Revoked) => {
      format!("Logged out from {url} and ended the session on the server.")
    }
    (None, ServerSession::AlreadyEnded) => {
      format!("Logged out from {url}. The session had already ended on the server.")
    }
    (None, _) if !had_login => format!("No saved login for {url}."),
    (None, _) => format!("Logged out from {url}."),
  };
  output::print_success(&message);
  if let Some(problem) = problem {
    output::print_warning(&format!(
      "Couldn't end the session on the server: {problem}. It stays valid there until it expires."
    ));
  }
  if let Some(note) = revoke_note {
    output::print_info(note);
  }
  Ok(0)
}

/// `dopbase logout` with DOPBASE_TOKEN hidden for that one command, keeping
/// the --data-dir and --server this logout was given. PowerShell, which
/// Windows hints are written for, can only drop it for the whole session.
fn logout_without_token(flags: &LogoutFlags<'_>) -> String {
  #[cfg(not(windows))]
  let mut command = "env -u DOPBASE_TOKEN dopbase".to_owned();
  #[cfg(windows)]
  let mut command = "Remove-Item Env:DOPBASE_TOKEN; dopbase".to_owned();
  if let Some(data_dir) = flags.data_dir {
    command.push_str(" --data-dir ");
    command.push_str(&output::shell_quote(&data_dir.display().to_string()));
  }
  if let Some(server) = flags.server {
    command.push_str(" --server ");
    command.push_str(&output::shell_quote(server));
  }
  command.push_str(" logout");
  command
}

/// Ask the server to end a saved CLI session. The local files go either way.
async fn end_server_session(
  server: &ResolvedServer,
  token: String,
) -> (ServerSession, Option<String>) {
  let api_client = match client::ApiClient::new(server, Some(token)) {
    Ok(api_client) => api_client,
    Err(error) => return (ServerSession::NotReached, Some(first_line(&error))),
  };
  let request = api_client.request(Method::POST, api::auth::LOGOUT, None);
  match tokio::time::timeout(LOGOUT_TIMEOUT, request).await {
    Ok(Ok(_)) => (ServerSession::Revoked, None),
    Ok(Err(error)) if client::is_authentication_error(&error) => {
      (ServerSession::AlreadyEnded, None)
    }
    Ok(Err(error)) => (ServerSession::NotReached, Some(first_line(&error))),
    Err(_) => (
      ServerSession::NotReached,
      Some(format!(
        "{} did not answer within {} seconds",
        server.url,
        LOGOUT_TIMEOUT.as_secs()
      )),
    ),
  }
}

/// Transport errors carry advice on later lines that doesn't fit a warning.
fn first_line(error: &anyhow::Error) -> String {
  let message = error.to_string();
  message
    .lines()
    .next()
    .unwrap_or_default()
    .trim_end_matches('.')
    .to_owned()
}
