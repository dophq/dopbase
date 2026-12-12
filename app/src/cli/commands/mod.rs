//! Feature-owned CLI command modules.
//!
//! Each command keeps its Clap arguments, help text, handler, and private
//! support code together. This file routes parsed commands, re-exports the
//! small set of helpers used outside their owning module, and holds the
//! notice that removed and replaced commands print.

pub mod access;
pub mod admin;
pub mod audit;
pub mod auth;
pub mod backup;
pub mod cache;
pub mod client;
pub mod environment;
pub mod export;
pub mod import;
pub mod init;
pub mod project;
pub mod restore;
pub mod run;
pub mod secret;
pub mod server;
pub mod token;
pub mod update;

#[doc(hidden)]
pub use super::output::{render_fields, render_table};
#[doc(hidden)]
pub use super::prompt::remove_one_line_ending;
pub use admin::{
  complete_factory_reset, connection_is_local, factory_reset_archive_path,
  factory_reset_confirmation_matches, factory_reset_quarantine_path, validate_factory_reset_target,
};
pub use client::{insecure_transport_warning, server_switch_confirmed, status_document};
pub use run::{Selection, SelectionOptions, runner_environment, select};

use super::{args::*, local_config, output};
use anyhow::{Result, bail};
use serde::Serialize;

/// Clap parser for a secret key named in `--only`, `--preserve-env` or
/// `--mount`, so every command gives the same message for a bad name.
pub(crate) fn parse_key(value: &str) -> Result<String, String> {
  if crate::utils::env_layout::valid_key(value) {
    Ok(value.to_owned())
  } else {
    Err("keys use letters, numbers, and '_', and cannot start with a number".into())
  }
}

pub async fn execute(cli: Cli) -> Result<i32> {
  let server_argument = cli.server.clone();
  let data_dir = cli.data_dir.clone();
  let json_output = cli.json;
  match cli.command {
    Command::Server { command } => {
      if server_argument.is_some() {
        bail!("--server cannot be used with local `dopbase server` commands");
      }
      server::execute(command, data_dir, json_output).await
    }
    Command::Connect { target, yes } => {
      if server_argument.is_some() {
        bail!(
          "--server cannot be used with `dopbase connect`. Pass the destination as the positional server"
        );
      }
      client::connect(&target, yes, data_dir.as_deref(), json_output).await?;
      Ok(0)
    }
    Command::Status => {
      client::show_status(server_argument.as_deref(), data_dir.as_deref(), json_output).await?;
      Ok(0)
    }
    Command::Client { command } => match command {
      None => removed_notice(client::CLIENT_REMOVED, None, None, json_output),
      Some(ClientCommand::Connect { .. }) => removed_notice(
        client::CONNECT_REMOVED,
        Some("dopbase connect"),
        None,
        json_output,
      ),
      Some(ClientCommand::Status) => removed_notice(
        client::STATUS_REMOVED,
        Some("dopbase status"),
        None,
        json_output,
      ),
    },
    Command::Login(args) => {
      let server = local_config::resolve(server_argument.as_deref(), data_dir.as_deref())?;
      auth::login(&server, args, json_output).await
    }
    Command::Logout => {
      let server = local_config::resolve(server_argument.as_deref(), data_dir.as_deref())?;
      let flags = auth::LogoutFlags {
        server: server_argument.as_deref(),
        data_dir: data_dir.as_deref(),
      };
      auth::logout(&server, flags, json_output).await
    }
    Command::Admin { command } => {
      if server_argument.is_some() {
        bail!("--server cannot be used with local `dopbase admin` commands");
      }
      admin::execute(command, data_dir, json_output).await
    }
    Command::Update => update::run(json_output).await,
    command => {
      let server = local_config::resolve(server_argument.as_deref(), data_dir.as_deref())?;
      execute_client(command, &server, json_output).await
    }
  }
}

async fn execute_client(
  command: Command,
  server: &local_config::ResolvedServer,
  json_output: bool,
) -> Result<i32> {
  match command {
    Command::Init(args) => init::execute(server, args, json_output).await,
    Command::Project { command } => project::execute(command, server, json_output).await,
    Command::Env { command } => environment::execute(command, server, json_output).await,
    Command::Secret { command } => secret::execute(command, server, json_output).await,
    Command::Audit { command } => audit::execute(command, server, json_output).await,
    Command::Import(args) => import::execute(server, args, json_output).await,
    Command::Export(args) => export::execute(server, args, json_output).await,
    Command::Token { command } => token::execute(command, server, json_output).await,
    Command::Access(args) => access::execute(server, args, json_output).await,
    Command::Run(args) => run::execute(server, args).await,
    Command::Cache { command } => cache::execute(command, server, json_output),
    Command::Backup(args) => backup::execute(server, args, json_output).await,
    Command::Restore(args) => restore::execute(server, args, json_output).await,
    _ => bail!("unsupported command"),
  }
}

#[derive(Serialize)]
struct RemovedOutput<'a> {
  success: bool,
  info: RemovedInfo<'a>,
}

#[derive(Serialize)]
struct RemovedInfo<'a> {
  code: &'static str,
  message: &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  replacement: Option<&'a str>,
  /// A server an older Dopbase started in the background, still running.
  #[serde(skip_serializing_if = "Option::is_none")]
  running_pid: Option<u32>,
}

/// Say what replaced a removed command. The command does nothing else and
/// exits with 1, so a script that still calls it stops.
fn removed_notice(
  message: &str,
  replacement: Option<&str>,
  running_pid: Option<u32>,
  json_output: bool,
) -> Result<i32> {
  if json_output {
    output::print_json(&serde_json::to_value(RemovedOutput {
      success: false,
      info: RemovedInfo {
        code: if replacement.is_some() {
          "COMMAND_REPLACED"
        } else {
          "COMMAND_REMOVED"
        },
        message,
        replacement,
        running_pid,
      },
    })?)?;
  } else {
    output::print_info(message);
    if let Some(pid) = running_pid {
      output::print_info(&format!("{}.", crate::server::legacy_background_hint(pid)));
    }
  }
  Ok(1)
}
