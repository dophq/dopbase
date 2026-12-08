//! Servers a project file names are only sent credentials after you confirm
//! them once. A cloned repository can name any server, and a token sent to
//! the wrong one is a leaked token.

use super::{
  client::CliCancelled,
  commands::insecure_transport_warning,
  local_config::{self, ResolvedServer, ServerSource},
  output, prompt, session,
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
  // `connect` warns about the same URL. Without this, one yes here would
  // send passwords and secrets unencrypted without that warning ever shown.
  if server.url.starts_with("http://") {
    output::print_warning(&insecure_transport_warning(&server.url));
  }
  if !io::stdin().is_terminal() {
    bail!(
      "{} isn't trusted yet. Run a dopbase command here in a terminal to trust it, or set {ENV_SERVER}={}",
      server.url,
      server.url
    );
  }
  if !prompt::choice(
    &format!("Trust this server {} and continue?", server.url),
    false,
    CliCancelled::Confirmation,
  )? {
    return Err(CliCancelled::Confirmation.into());
  }
  remember(server)?;
  eprintln!("Trusted {}.", server.url);
  Ok(())
}

/// Whether credentials may go to the active server without asking.
pub fn is_trusted(server: &ResolvedServer) -> Result<bool> {
  if !matches!(server.source, ServerSource::Project) {
    return Ok(true);
  }
  // A project file naming the server your global file saves picks nothing
  // you didn't pick yourself.
  if server
    .config
    .server
    .as_deref()
    .and_then(|saved| local_config::normalize(saved).ok())
    .is_some_and(|saved| saved == server.url)
  {
    return Ok(true);
  }
  // A saved credential counts only once it decrypts and names this server.
  // A file merely being there isn't proof: the old single `session` file
  // and a folder token can belong to another server. One that can't be read
  // falls through to the list, so a damaged file asks instead of trusting.
  if matches!(session::load(server), Ok(Some(_))) {
    return Ok(true);
  }
  if let Some(file) = &server.project_file
    && matches!(
      session::load_slot(server, session::Slot::Folder(&file.folder)),
      Ok(Some(_))
    )
  {
    return Ok(true);
  }
  Ok(read(data_directory(server)?)?.contains(&server.url))
}

/// Adds the active server to the trusted list.
pub fn remember(server: &ResolvedServer) -> Result<()> {
  let directory = data_directory(server)?;
  // The first command on a new machine can be one run in a cloned
  // repository, which makes this the file that creates the data directory.
  crate::config::ensure_data_dir(directory)?;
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
