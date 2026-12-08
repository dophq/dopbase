use super::{ServerCommand, ServerLaunchArgs, args};
use crate::cli::{commands::removed_notice, output};
use crate::config::{ServerConfig, ServerOverrides, resolve_data_dir};
use anyhow::{Result, bail};
use serde::Serialize;
use std::path::{Path, PathBuf};

pub(crate) async fn execute(
  command: ServerCommand,
  data_dir: Option<PathBuf>,
  json_output: bool,
) -> Result<i32> {
  match command {
    ServerCommand::Setup(args) => super::setup::execute(args, data_dir, json_output).await,
    ServerCommand::Start(args) => {
      if args.background {
        return removed_notice(
          args::BACKGROUND_REMOVED,
          Some("dopbase server start"),
          None,
          json_output,
        );
      }
      if json_output {
        bail!("--json cannot be used with `dopbase server start`");
      }
      let mut overrides = launch_overrides(args.launch, data_dir);
      overrides.web_ui = args.no_web_ui.then_some(false);
      crate::server::serve(ServerConfig::load(&overrides)?).await?;
      Ok(0)
    }
    ServerCommand::Up(_) => removed_notice(
      args::BACKGROUND_REMOVED,
      Some("dopbase server start"),
      None,
      json_output,
    ),
    ServerCommand::Stop(_) | ServerCommand::Down(_) => removed_notice(
      args::STOP_REMOVED,
      None,
      still_running(data_dir.as_deref()),
      json_output,
    ),
    ServerCommand::Restart(_) => removed_notice(
      args::RESTART_REMOVED,
      Some("dopbase server start"),
      still_running(data_dir.as_deref()),
      json_output,
    ),
    ServerCommand::Logs(_) => removed_notice(args::LOGS_REMOVED, None, None, json_output),
    ServerCommand::Status => server_status(data_dir.as_deref(), json_output),
  }
}

/// A server an older Dopbase left running in the background, for the
/// notices of the commands that used to manage it.
fn still_running(data_dir: Option<&Path>) -> Option<u32> {
  let data_dir = resolve_data_dir(data_dir).ok()?;
  crate::server::legacy_background_pid(&data_dir)
}

fn launch_overrides(
  args: ServerLaunchArgs,
  data_dir: Option<PathBuf>,
) -> ServerOverrides {
  ServerOverrides {
    data_dir,
    docs: args.docs(),
    web_ui: None,
    config_path: args.config,
    public_url: args.public_url,
    port: args.port,
    host: args.host,
    shutdown_grace_seconds: args.shutdown_grace_seconds,
    master_key_path: args.master_key_file,
  }
}

pub(super) fn load_server_config(
  args: ServerLaunchArgs,
  data_dir: Option<PathBuf>,
) -> Result<ServerConfig> {
  ServerConfig::load(&launch_overrides(args, data_dir))
}

#[derive(Serialize)]
struct StatusOutput<'a> {
  status: &'static str,
  /// `background` only for a server an older Dopbase left running.
  mode: Option<&'static str>,
  data_dir: &'a Path,
  #[serde(skip_serializing_if = "Option::is_none")]
  pid: Option<u32>,
}

fn server_status(
  data_dir: Option<&Path>,
  json_output: bool,
) -> Result<i32> {
  let config = ServerConfig::load(&ServerOverrides {
    data_dir: data_dir.map(Path::to_path_buf),
    ..Default::default()
  })?;
  let running = crate::server::InstanceLock::is_held(&config.database_url)?;
  let legacy_pid = crate::server::legacy_background_pid(&config.data_dir);
  let up = running || legacy_pid.is_some();
  let mode = match legacy_pid {
    Some(_) => Some("background"),
    None => running.then_some("foreground"),
  };
  if json_output {
    output::print_json(&serde_json::to_value(StatusOutput {
      status: if up { "running" } else { "stopped" },
      mode,
      data_dir: &config.data_dir,
      pid: legacy_pid,
    })?)?;
  } else {
    let data_dir = config.data_dir.display();
    match legacy_pid {
      Some(pid) => println!(
        "Server:     running (background, started by an older Dopbase)\nPID:        {pid}\nData:       {data_dir}\nStop with:  kill {pid}"
      ),
      None if running => println!("Server:     running\nData:       {data_dir}"),
      None => println!("Server:     stopped\nData:       {data_dir}"),
    }
  }
  Ok(i32::from(!up))
}
