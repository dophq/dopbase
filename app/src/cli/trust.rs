//! Servers a project file names are only sent credentials after you confirm
//! them once. A cloned repository can name any server, and a token sent to
//! the wrong one is a leaked token.

use super::{
  client::CliCancelled,
  local_config::{ResolvedServer, ServerSource},
  prompt, session,
};
use crate::constants::config::ENV_SERVER;
use anyhow::{Context, Result, bail};
use std::{
  fs,
  io::{self, ErrorKind, IsTerminal, Write},
  path::Path,
};

const TRUSTED_SERVERS_FILENAME: &str = "trusted-servers";

/// Stops unless the active server may receive credentials. Only a server
/// that came from a project file needs this: a flag, `DOPBASE_SERVER` and
/// the global file are your own choice.
pub fn ensure(server: &ResolvedServer) -> Result<()> {
  if is_trusted(server)? {
    return Ok(());
  }
  let file = server.project_file.as_ref().map_or_else(
    || "The project file".to_owned(),
    |file| file.path.display().to_string(),
  );
  let question = format!(
    "{file} names the server {}, which this computer hasn't used. Send your credentials to it?",
    server.url
  );
  if !io::stdin().is_terminal() {
    bail!(
      "{file} names the server {}, which this computer hasn't used. Confirm it once by running a Dopbase command here in a terminal, or set {ENV_SERVER}={}",
      server.url,
      server.url
    );
  }
  if !prompt::choice(&question, false, CliCancelled::Confirmation)? {
    return Err(CliCancelled::Confirmation.into());
  }
  remember(server)
}

/// Whether credentials may go to the active server without asking.
pub fn is_trusted(server: &ResolvedServer) -> Result<bool> {
  if !matches!(server.source, ServerSource::Project) {
    return Ok(true);
  }
  if session::is_saved(server)? {
    return Ok(true);
  }
  if let Some(file) = &server.project_file
    && session::is_slot_saved(server, session::Slot::Folder(&file.folder))?
  {
    return Ok(true);
  }
  Ok(read(data_directory(server)?)?.contains(&server.url))
}

/// Adds the active server to the trusted list.
pub fn remember(server: &ResolvedServer) -> Result<()> {
  let directory = data_directory(server)?;
  let mut servers = read(directory)?;
  if servers.contains(&server.url) {
    return Ok(());
  }
  servers.push(server.url.clone());
  let mut text = Vec::new();
  for url in &servers {
    writeln!(text, "{url}")?;
  }
  crate::utils::private_file::write(&directory.join(TRUSTED_SERVERS_FILENAME), &text, true)
}

fn read(directory: &Path) -> Result<Vec<String>> {
  let path = directory.join(TRUSTED_SERVERS_FILENAME);
  match fs::read_to_string(&path) {
    Ok(text) => Ok(
      text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect(),
    ),
    Err(error) if error.kind() == ErrorKind::NotFound => Ok(Vec::new()),
    Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
  }
}

fn data_directory(server: &ResolvedServer) -> Result<&Path> {
  server
    .config_path
    .parent()
    .context("client configuration path has no parent directory")
}
