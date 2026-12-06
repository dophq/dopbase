use super::RunArgs;
use super::cache::{self as runtime_cache, RuntimeLoad, RuntimeSource, ScopeRefused};
use super::launch;
use super::mount;
use super::selection::{SelectionOptions, select};
use super::supervise::{self, Signals};
use crate::cli::{
  client::{self, ApiClient, Credential, CredentialSource},
  local_config::{self, EnvironmentSelection, ResolvedServer},
};
use crate::constants::{config::ENV_RUN_ENVIRONMENT, tokens::RUNNER_TOKEN_PREFIX};
use anyhow::{Result, bail};
use std::{collections::HashMap, env};

pub(crate) async fn execute(
  server: &local_config::ResolvedServer,
  args: RunArgs,
) -> Result<i32> {
  let RunArgs {
    environment,
    only,
    allow_missing,
    preserve_env,
    mount,
    shell_command,
    command,
  } = args;
  // Flag mistakes stop here, before any sign-in or network call.
  let launch = launch::resolve(
    command,
    shell_command,
    &mount,
    env::var_os("SHELL").as_deref(),
  )?;
  let options = SelectionOptions {
    only,
    allow_missing,
    preserve_env,
    mount,
  };
  let mut credential = client::credential(server)?;
  // Run handles the login fallback itself, below, so whether the token is a
  // runner token, the line it prints and the cache it uses all follow the
  // credential that worked.
  let fallback = credential.fallback.take();
  let api = client::authenticated_client(server, credential)?;
  let mut attempt = load_runtime(server, &api, environment.clone()).await;
  if let (Err(error), Some(login)) = (&attempt.loaded, fallback)
    && client::is_authentication_error(error)
  {
    eprintln!(
      "Dopbase warning: {} refused the token saved for this folder. Using your login instead. Run `dopbase login` here to save a new token, or `dopbase logout` to remove it.",
      server.url
    );
    let api = ApiClient::for_credential(
      server,
      Credential {
        token: Some(login),
        source: CredentialSource::EncryptedSession,
        ..Credential::default()
      },
    )?;
    attempt = load_runtime(server, &api, environment).await;
  }
  let RuntimeAttempt {
    loaded,
    runner,
    selection: chosen,
  } = attempt;
  let loaded = match loaded {
    Err(error) if client::is_authentication_error(&error) => {
      bail!(
        "Dopbase authentication failed. Run `dopbase login` again or set a valid DOPBASE_TOKEN."
      )
    }
    Err(error) if error.downcast_ref::<ScopeRefused>().is_some() => {
      match chosen.as_ref().filter(|chosen| chosen.is_saved()) {
        Some(selection) => bail!(
          "{error} {} came from {}.",
          selection.reference,
          selection.origin
        ),
        None => return Err(error),
      }
    }
    Err(error) if error.to_string().contains("ENVIRONMENT_NOT_FOUND") => {
      match chosen.as_ref().filter(|chosen| chosen.is_saved()) {
        Some(selection)
          if matches!(
            selection.origin,
            local_config::EnvironmentOrigin::GlobalFile(_)
          ) =>
        {
          bail!(
            "Saved default environment {} is unavailable. Set a new one with `dopbase env default <ENVIRONMENT_REF>` or clear it with `dopbase env default --clear`.",
            selection.reference
          )
        }
        Some(selection) => bail!(
          "Environment {} from {} is unavailable. Change it there, or pass ENVIRONMENT_REF.",
          selection.reference,
          selection.origin
        ),
        None => return Err(error),
      }
    }
    result => result?,
  };
  match &loaded.source {
    RuntimeSource::Live { cache_warning } => {
      if let Some(warning) = cache_warning {
        eprintln!("Dopbase warning: {warning}");
      }
    }
    RuntimeSource::Cache {
      fetched_at,
      age,
      reason,
    } => {
      eprintln!(
        "Dopbase warning: {}. Using encrypted cache fetched at {fetched_at} ({age} old).",
        reason.trim_end_matches('.')
      );
    }
  }
  let loaded_count = loaded.entries.len();
  let selection = select(loaded.entries, &options, |key| env::var_os(key).is_some())?;
  if !selection.skipped.is_empty() {
    eprintln!(
      "Dopbase warning: skipped reserved name(s): {}",
      selection.skipped.join(", ")
    );
  }
  if !selection.blocked.is_empty() {
    eprintln!(
      "Dopbase warning: skipped name(s) that can load code into the child: {}. Name them in --only to inject them.",
      selection.blocked.join(", ")
    );
  }
  if !selection.missing.is_empty() {
    eprintln!(
      "Dopbase warning: --only key(s) not stored: {}",
      selection.missing.join(", ")
    );
  }
  if !selection.dangerous.is_empty() {
    eprintln!(
      "Dopbase warning: these names can change how programs load or run: {}",
      selection.dangerous.join(", ")
    );
  }
  if !selection.preserved.is_empty() {
    eprintln!(
      "Dopbase: kept existing value for: {}",
      selection.preserved.join(", ")
    );
  }
  let delivered = selection.inject.len() + selection.mount.len();
  let mut injected = if delivered == loaded_count {
    format!("{loaded_count} key(s)")
  } else {
    format!("{delivered} of {loaded_count} key(s)")
  };
  match selection.mount.len() {
    0 => {}
    1 => injected.push_str(", 1 as a file"),
    count => injected.push_str(&format!(", {count} as files")),
  }
  // The shell's name only: never its path or the command string.
  let shell = launch
    .shell_name()
    .map(|name| format!(", shell={name}"))
    .unwrap_or_default();
  // A runner token's output usually lands in CI logs, so it keeps the
  // token's environment to itself.
  if runner {
    eprintln!(
      "Dopbase: {injected} on {}, source={}{shell}",
      server.url,
      loaded.source.as_str()
    );
  } else {
    let origin = chosen
      .as_ref()
      .map(|chosen| format!(", from {}", chosen.origin))
      .unwrap_or_default();
    eprintln!(
      "Dopbase: {}/{} ({}) on {}{origin}, {injected}, source={}{shell}",
      loaded.project,
      loaded.environment,
      loaded.environment_id,
      server.url,
      loaded.source.as_str(),
    );
  }
  let signals = Signals::detect();
  if !selection.mount.is_empty() {
    // Dopbase stays alive as the parent here: it writes the files, runs the
    // child, and deletes them when the child ends.
    return mount::run(
      &launch,
      selection.inject,
      &selection.mount,
      &loaded.files,
      signals,
    )
    .await;
  }
  let (program, mut child_command) = launch.command(&HashMap::new())?;
  child_command.env_remove("DOPBASE_TOKEN");
  for entry in selection.inject {
    child_command.env(entry.key, entry.value);
  }
  // With no terminal to signal every step of a shell string, Dopbase stays
  // as the parent and signals them itself. A single program gets signals
  // directly, so it still replaces Dopbase below.
  if signals == Signals::Group && launch.shell_name().is_some() {
    let status = supervise::run(child_command, &program, signals).await?;
    return Ok(supervise::exit_code(status));
  }
  #[cfg(unix)]
  {
    use anyhow::Context;
    use std::os::unix::process::CommandExt;

    let error = child_command.as_std_mut().exec();
    Err(error).with_context(|| format!("failed to start {program}"))
  }
  // Windows can't replace a process, so Dopbase waits for the command.
  #[cfg(not(unix))]
  {
    let status = supervise::run(child_command, &program, signals).await?;
    Ok(supervise::exit_code(status))
  }
}

struct RuntimeAttempt {
  loaded: Result<RuntimeLoad>,
  runner: bool,
  /// The environment asked for. A runner token without one runs its own.
  selection: Option<EnvironmentSelection>,
}

/// Loads the secrets with `api`. A runner token reaches one environment, so
/// the token decides it; any reference only checks it.
async fn load_runtime(
  server: &ResolvedServer,
  api: &ApiClient,
  argument: Option<String>,
) -> RuntimeAttempt {
  let runner = api
    .credential_token()
    .is_ok_and(|token| token.starts_with(RUNNER_TOKEN_PREFIX));
  let selection = if runner {
    let origin = if argument.is_some() {
      local_config::EnvironmentOrigin::Argument
    } else {
      local_config::EnvironmentOrigin::Variable
    };
    // The global default belongs to a person, not to the repository, so a
    // runner token checks against the project file only.
    runner_environment(argument, env::var(ENV_RUN_ENVIRONMENT)).map(|reference| {
      reference
        .map(|reference| EnvironmentSelection {
          reference: server.qualify(&reference),
          origin,
        })
        .or_else(|| server.project_environment())
    })
  } else {
    server.environment(argument).map(Some)
  };
  let selection = match selection {
    Ok(selection) => selection,
    Err(error) => {
      return RuntimeAttempt {
        loaded: Err(error),
        runner,
        selection: None,
      };
    }
  };
  let reference = selection
    .as_ref()
    .map(|selection| selection.reference.as_str());
  let loaded = match (runner, reference) {
    (true, expected) => runtime_cache::load_runner(server, api, expected).await,
    (false, Some(reference)) => runtime_cache::load(server, api, reference).await,
    (false, None) => Err(anyhow::anyhow!("no environment was selected")),
  };
  RuntimeAttempt {
    loaded,
    runner,
    selection,
  }
}

/// The reference the argument or `DOPBASE_ENV` names, if any. With a runner
/// token this is all there is: it only checks the token's environment, and
/// the saved default, which belongs to people, is ignored.
pub fn runner_environment(
  argument: Option<String>,
  environment: Result<String, env::VarError>,
) -> Result<Option<String>> {
  if argument.is_some() {
    return Ok(argument);
  }
  match environment {
    Ok(reference) if reference.is_empty() => bail!("DOPBASE_ENV is set but empty"),
    Ok(reference) => Ok(Some(reference)),
    Err(env::VarError::NotUnicode(_)) => bail!("DOPBASE_ENV contains invalid Unicode"),
    Err(env::VarError::NotPresent) => Ok(None),
  }
}
