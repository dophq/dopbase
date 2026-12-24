use app::cli::{
  client::ApiClient,
  local_config::{ClientConfig, ResolvedServer, ServerSource},
  runtime_cache::{self, RuntimeSource},
};
use axum::{
  Json, Router,
  extract::{Query, State},
  http::StatusCode,
  response::IntoResponse,
  routing::get,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::sync::{
  Arc,
  atomic::{AtomicU8, AtomicUsize, Ordering},
};
use std::{fs, path::PathBuf, time::Duration};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const TOKEN: &str = "dbt_cache_credential_marker";
const SECRET: &str = "cached-secret-marker";

fn make_server(
  directory: &TempDir,
  url: &str,
) -> ResolvedServer {
  ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  }
}

fn cache_paths(server: &ResolvedServer) -> (PathBuf, PathBuf, PathBuf) {
  let root = server.config_path.parent().unwrap();
  let directory = root.join("run-cache");
  // `ApiClient::new` caches under your login.
  let name = format!(
    "{:x}",
    Sha256::digest(format!("{}\0login", server.url).as_bytes())
  );
  (
    root.join("run-cache-key"),
    directory.join(&name),
    directory.join(format!("{name}.lock")),
  )
}

/// Mode 10 is an older server, which refuses a runner's reference to
/// another environment with its old message.
async fn resolve_handler(
  State(mode): State<Arc<AtomicU8>>,
  Query(query): Query<std::collections::HashMap<String, String>>,
) -> axum::response::Response {
  if mode.load(Ordering::SeqCst) == 10
    && query.get("reference").map(String::as_str) != Some("env_01CACHE")
  {
    return (
      StatusCode::FORBIDDEN,
      Json(
        json!({"error":{"TOKEN_SCOPE_INVALID":"The runner token cannot access this environment."}}),
      ),
    )
      .into_response();
  }
  match mode.load(Ordering::SeqCst) {
    7 => {
      return (
        StatusCode::SERVICE_UNAVAILABLE,
        "<html>proxy-error-marker</html>",
      )
        .into_response();
    }
    8 => return (StatusCode::UNAUTHORIZED, "proxy-error-marker").into_response(),
    9 => return (StatusCode::OK, "<html>proxy-error-marker</html>").into_response(),
    1 => (
      StatusCode::SERVICE_UNAVAILABLE,
      Json(json!({"error":{"SERVER_UNAVAILABLE":"try later"}})),
    ),
    2 => (
      StatusCode::UNAUTHORIZED,
      Json(json!({"error":{"AUTHENTICATION_REQUIRED":"sign in"}})),
    ),
    4 => (
      StatusCode::NOT_FOUND,
      Json(json!({"error":{"ENVIRONMENT_NOT_FOUND":"missing"}})),
    ),
    _ => (StatusCode::OK, Json(json!({"data":{"id":"env_01CACHE"}}))),
  }
  .into_response()
}

async fn runtime_handler(State(mode): State<Arc<AtomicU8>>) -> impl IntoResponse {
  if mode.load(Ordering::SeqCst) == 3 {
    return (StatusCode::OK, Json(json!({"data":{"invalid":true}})));
  }
  if mode.load(Ordering::SeqCst) == 5 {
    return (
      StatusCode::OK,
      Json(json!({
        "data": {
          "project": "payment-service",
          "environment": "development",
          "environmentId": "env_01CACHE",
          "entries": [{"key":"","value":"invalid"}]
        }
      })),
    );
  }
  if mode.load(Ordering::SeqCst) == 6 {
    let oversized = "x".repeat(4 * 1024 * 1024 + 1);
    return (StatusCode::OK, Json(json!({"data":{"padding":oversized}})));
  }
  (
    StatusCode::OK,
    Json(json!({
      "data": {
        "project": "payment-service",
        "environment": "development",
        "environmentId": "env_01CACHE",
        "entries": [{"key":"API_TOKEN","value":SECRET}],
        "files": {"API_TOKEN": {"name":"token.pem","encoding":"text","size":20}}
      }
    })),
  )
}

/// Mode 1 is an outage, mode 10 an older server without the route. Like
/// the server, it refuses a reference to another environment.
async fn runner_handler(
  State(mode): State<Arc<AtomicU8>>,
  Query(query): Query<std::collections::HashMap<String, String>>,
) -> impl IntoResponse {
  if let Some(reference) = query.get("reference")
    && mode.load(Ordering::SeqCst) == 0
    && ![
      "env_01CACHE",
      "payment-service/development",
      "prj_01CACHE/development",
    ]
    .contains(&reference.as_str())
  {
    return (
      StatusCode::FORBIDDEN,
      Json(json!({"error":{"TOKEN_SCOPE_INVALID":format!(
        "The runner token cannot access {reference}."
      )}})),
    );
  }
  match mode.load(Ordering::SeqCst) {
    1 => (
      StatusCode::SERVICE_UNAVAILABLE,
      Json(json!({"error":{"SERVER_UNAVAILABLE":"try later"}})),
    ),
    10 => (
      StatusCode::NOT_FOUND,
      Json(json!({"error":{"REQUEST_INVALID":"The requested API route was not found."}})),
    ),
    _ => (
      StatusCode::OK,
      Json(json!({
        "data": {
          "projectId": "prj_01CACHE",
          "project": "payment-service",
          "environment": "development",
          "environmentId": "env_01CACHE",
          "revision": "rev-1",
          "entries": [{"key":"API_TOKEN","value":SECRET}]
        }
      })),
    ),
  }
}

async fn start_server() -> (Arc<AtomicU8>, String, tokio::task::JoinHandle<()>) {
  let mode = Arc::new(AtomicU8::new(0));
  let router = Router::new()
    .route("/api/v1/runtime/secrets", get(runner_handler))
    .route("/api/v1/environments/resolve", get(resolve_handler))
    .route(
      "/api/v1/environments/{id}/secrets/runtime",
      get(runtime_handler),
    )
    .with_state(mode.clone());
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let task = tokio::spawn(async move {
    axum::serve(listener, router).await.unwrap();
  });
  (mode, format!("http://{address}"), task)
}

#[tokio::test]
async fn live_fetch_refreshes_encrypted_cache_and_falls_back_only_on_availability_errors() {
  let (mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let server = make_server(&directory, &url);
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();

  let live = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap();
  assert!(matches!(live.source, RuntimeSource::Live { .. }));
  assert_eq!(live.files["API_TOKEN"].name, "token.pem");

  // Only the Unix mode checks read the key and lock paths.
  #[cfg_attr(not(unix), allow(unused_variables))]
  let (key_path, cache_path, lock_path) = cache_paths(&server);
  let stored = fs::read(&cache_path).unwrap();
  for marker in [
    SECRET,
    "API_TOKEN",
    "payment-service",
    "development",
    &url,
    TOKEN,
  ] {
    assert!(
      !stored
        .windows(marker.len())
        .any(|window| window == marker.as_bytes())
    );
  }

  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
      fs::metadata(directory.path()).unwrap().permissions().mode() & 0o777,
      0o700
    );
    assert_eq!(
      fs::metadata(cache_path.parent().unwrap())
        .unwrap()
        .permissions()
        .mode()
        & 0o777,
      0o700
    );
    for path in [&key_path, &cache_path, &lock_path] {
      assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
      );
    }
    for path in [&key_path, &cache_path, &lock_path] {
      fs::set_permissions(path, std::fs::Permissions::from_mode(0o644)).unwrap();
    }
  }

  mode.store(1, Ordering::SeqCst);
  let cached = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap();
  assert!(matches!(cached.source, RuntimeSource::Cache { .. }));
  assert_eq!(cached.entries[0].value, SECRET);
  // The cache remembers which entries are files, so an offline run can
  // still mount them.
  assert_eq!(cached.files["API_TOKEN"].name, "token.pem");
  assert_eq!(
    cached.files["API_TOKEN"].encoding,
    app::modules::secrets::model::FileEncoding::Text
  );

  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    for path in [&key_path, &cache_path, &lock_path] {
      assert_eq!(
        fs::metadata(path).unwrap().permissions().mode() & 0o777,
        0o600
      );
    }
  }

  mode.store(7, Ordering::SeqCst);
  let cached_from_proxy_error = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap();
  assert!(matches!(
    cached_from_proxy_error.source,
    RuntimeSource::Cache { .. }
  ));

  for (response_mode, expected_error) in [
    (8, "server returned 401 Unauthorized (non-JSON response)"),
    (9, "server returned an invalid JSON response"),
  ] {
    mode.store(response_mode, Ordering::SeqCst);
    let error = runtime_cache::load(&server, &api, "payment-service/development")
      .await
      .unwrap_err();
    let message = format!("{error:#}");
    assert!(message.contains(expected_error), "{message}");
    assert!(!message.contains("proxy-error-marker"));
  }

  mode.store(2, Ordering::SeqCst);
  let unauthorized = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  assert!(unauthorized.contains("AUTHENTICATION_REQUIRED"));

  mode.store(4, Ordering::SeqCst);
  let not_found = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  assert!(not_found.contains("ENVIRONMENT_NOT_FOUND"));

  mode.store(3, Ordering::SeqCst);
  let invalid = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  assert!(invalid.contains("runtime response was invalid"));

  mode.store(5, Ordering::SeqCst);
  let invalid_entry = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  assert!(invalid_entry.contains("invalid environment variable name"));

  mode.store(6, Ordering::SeqCst);
  let oversized = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  assert!(oversized.contains("maximum allowed size"));

  mode.store(0, Ordering::SeqCst);
  let original_key = fs::read(&key_path).unwrap();
  fs::write(&key_path, b"invalid").unwrap();
  let live_with_warning = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap();
  assert!(matches!(
    live_with_warning.source,
    RuntimeSource::Live {
      cache_warning: Some(_)
    }
  ));

  fs::write(&key_path, original_key).unwrap();
  task.abort();
  let offline = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap();
  assert!(matches!(offline.source, RuntimeSource::Cache { .. }));

  let mut tampered = fs::read(&cache_path).unwrap();
  let last = tampered.len() - 1;
  tampered[last] ^= 1;
  fs::write(&cache_path, tampered).unwrap();
  assert!(
    runtime_cache::load(&server, &api, "payment-service/development")
      .await
      .is_err()
  );

  let wrong_api = ApiClient::new(&server, Some("different-token".into())).unwrap();
  assert!(
    runtime_cache::load(&server, &wrong_api, "payment-service/development")
      .await
      .is_err()
  );
}

#[tokio::test]
async fn unavailable_server_without_cache_does_not_provide_runtime_values() {
  let (mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let server = make_server(&directory, &url);
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
  mode.store(1, Ordering::SeqCst);
  task.abort();

  let error = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  assert!(error.contains("Environment variables were not injected"));
  assert!(error.contains("child was not started"));
}

#[tokio::test]
async fn a_runner_token_loads_its_own_environment_and_a_reference_only_checks_it() {
  let (_mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let server = make_server(&directory, &url);
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();

  let loaded = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap();
  assert_eq!(loaded.source.as_str(), "live");
  assert_eq!(
    (loaded.project.as_str(), loaded.environment.as_str()),
    ("payment-service", "development")
  );
  assert_eq!(loaded.entries[0].value, SECRET);
  for reference in [
    "env_01CACHE",
    "payment-service/development",
    "prj_01CACHE/development",
  ] {
    runtime_cache::load_runner(&server, &api, Some(reference))
      .await
      .unwrap_or_else(|error| panic!("{reference}: {error}"));
  }
  let error = runtime_cache::load_runner(&server, &api, Some("payment-service/local"))
    .await
    .unwrap_err()
    .to_string();
  assert!(
    error.contains("The runner token cannot access payment-service/local."),
    "{error}"
  );
  assert!(!error.contains("development"), "{error}");
  task.abort();
}

#[tokio::test]
async fn a_runner_token_falls_back_to_its_cache_and_to_the_old_routes() {
  let (mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let server = make_server(&directory, &url);
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
  runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap();

  // Offline: the cached entry is found without a reference and still
  // checks one.
  mode.store(1, Ordering::SeqCst);
  let cached = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap();
  assert_eq!(cached.source.as_str(), "cache");
  assert_eq!(cached.entries[0].value, SECRET);
  let named = runtime_cache::load_runner(&server, &api, Some("prj_01CACHE/development"))
    .await
    .unwrap();
  assert_eq!(named.source.as_str(), "cache");
  let error = runtime_cache::load_runner(&server, &api, Some("payment-service/local"))
    .await
    .unwrap_err()
    .to_string();
  assert!(
    error.contains("The runner token cannot access payment-service/local."),
    "{error}"
  );
  assert!(!error.contains("development"), "{error}");

  // An older server: a reference takes the resolve + runtime routes.
  mode.store(10, Ordering::SeqCst);
  let legacy = runtime_cache::load_runner(&server, &api, Some("env_01CACHE"))
    .await
    .unwrap();
  assert_eq!(legacy.source.as_str(), "live");
  let error = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap_err()
    .to_string();
  assert!(
    error.contains("Pass ENVIRONMENT_REF or upgrade the server"),
    "{error}"
  );
  // The older server's refusal reads like the new one's.
  let error = runtime_cache::load_runner(&server, &api, Some("payment-service/local"))
    .await
    .unwrap_err()
    .to_string();
  assert!(
    error.contains(
      "The runner token cannot access payment-service/local. Drop the environment reference"
    ),
    "{error}"
  );

  // The old-route fetch kept the runner alias, so an offline run without a
  // reference still finds the cache.
  mode.store(1, Ordering::SeqCst);
  let cached = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap();
  assert_eq!(cached.source.as_str(), "cache");
  assert_eq!(cached.entries[0].value, SECRET);
  task.abort();
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn interactive_child_reads_from_the_terminal_and_returns_its_exit_status() {
  use super::support::{command, terminal::Terminal};
  let (_mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let mut command = command(directory.path());
  command
    .env("DOPBASE_TOKEN", TOKEN)
    .env("EXPECTED_SECRET", SECRET);
  command.args(["--server", &url, "run", "env_01CACHE", "--", "sh", "-c",
    r#"printf child-ready; IFS= read -r line; if [ "$line" = ping ] && [ "$API_TOKEN" = "$EXPECTED_SECRET" ]; then exit 23; else exit 42; fi"#]);
  let mut terminal = Terminal::new(command);
  terminal.reply("child-ready", "ping\n");
  assert_eq!(terminal.finish().code(), Some(23));
  assert!(!terminal.transcript.contains(SECRET));

  // What `ssh` and `claude` need from `--command`: a real terminal on stdin
  // and stdout, its size, and the keys typed into it. Dopbase execs the
  // shell without --mount and stays as the parent with it.
  let script = r#"[ -t 0 ] && [ -t 1 ] || exit 40
[ "$(stty size)" = "40 120" ] || exit 41
if [ -f "$API_TOKEN" ]; then token=$(cat "$API_TOKEN"); else token=$API_TOKEN; fi
printf child-ready; IFS= read -r line
if [ "$line" = ping ] && [ "$token" = "$EXPECTED_SECRET" ]; then exit 23; else exit 42; fi"#;
  for flags in [&["-c"][..], &["--mount", "API_TOKEN", "-c"]] {
    let mut command = command_for(&directory, &url);
    command
      .env_remove("SHELL")
      .args(["run", "env_01CACHE"])
      .args(flags)
      .arg(script);
    let mut terminal = Terminal::new(command);
    terminal.reply("child-ready", "ping\n");
    assert_eq!(
      terminal.finish().code(),
      Some(23),
      "{flags:?}: {}",
      terminal.transcript
    );
    assert!(
      terminal.transcript.contains("shell=sh"),
      "{}",
      terminal.transcript
    );
    assert!(!terminal.transcript.contains(SECRET), "{flags:?}");
  }
  task.abort();
}

/// The session folders under a mount root. The root's `.lock` stays.
#[cfg(unix)]
fn mount_sessions(root: &std::path::Path) -> Vec<String> {
  fs::read_dir(root)
    .unwrap()
    .flatten()
    .map(|entry| entry.file_name().to_string_lossy().into_owned())
    .filter(|name| name.starts_with("session-"))
    .collect()
}

#[cfg(unix)]
fn command_for(
  directory: &TempDir,
  url: &str,
) -> std::process::Command {
  let mut command = super::support::command(directory.path());
  command
    .env("DOPBASE_TOKEN", TOKEN)
    .env("EXPECTED_SECRET", SECRET)
    .args(["--server", url]);
  command
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ctrl_c_in_the_terminal_ends_a_command_string_and_mounted_files_still_go() {
  use super::support::terminal::Terminal;
  use std::os::unix::process::ExitStatusExt;
  let (_mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let runtime = directory.path().join("runtime");
  fs::create_dir(&runtime).unwrap();
  // The process that says it's ready is the one that keeps running. A shell
  // that prints and then starts `sleep` can miss a Ctrl-C in between on
  // Linux, and a subshell in place of `sh -c` can on macOS.
  let script = "sh -c 'printf child-ready; exec sleep 30'; exit 0";

  // Without --mount the shell took Dopbase's place, so Ctrl-C ends it as
  // it would end the shell on its own.
  let mut command = command_for(&directory, &url);
  command
    .env_remove("SHELL")
    .args(["run", "env_01CACHE", "-c", script]);
  let mut terminal = Terminal::new(command);
  terminal.reply("child-ready", "\x03");
  let status = terminal.finish();
  assert_eq!(
    status.signal(),
    Some(nix::libc::SIGINT),
    "{}",
    terminal.transcript
  );

  // With --mount Dopbase outlives the command, deletes the files and exits
  // the way a shell reports Ctrl-C.
  let mut command = command_for(&directory, &url);
  command
    .env_remove("SHELL")
    .env("XDG_RUNTIME_DIR", &runtime)
    .args(["run", "env_01CACHE", "--mount", "API_TOKEN", "-c"])
    .arg(format!(r#"[ -f "$API_TOKEN" ] || exit 40; {script}"#));
  let mut terminal = Terminal::new(command);
  terminal.reply("child-ready", "\x03");
  assert_eq!(
    terminal.finish().code(),
    Some(130),
    "{}",
    terminal.transcript
  );
  let root = runtime.join(format!("dopbase-run-{}", nix::unistd::geteuid()));
  assert_eq!(
    mount_sessions(&root),
    Vec::<String>::new(),
    "mounted files left behind"
  );
  task.abort();
}

use std::env::VarError;
#[test]
fn a_runner_reference_is_optional_and_comes_from_the_argument_or_variable() {
  use app::cli::commands::runner_environment;
  assert_eq!(
    runner_environment(None, Err(VarError::NotPresent)).unwrap(),
    None
  );
  assert_eq!(
    runner_environment(Some("env_explicit".into()), Ok("env_variable".into())).unwrap(),
    Some("env_explicit".into())
  );
  assert_eq!(
    runner_environment(None, Ok("env_variable".into())).unwrap(),
    Some("env_variable".into())
  );
}

#[test]
fn cmd_reads_a_variable_with_percent_signs_and_other_shells_with_a_dollar() {
  use app::cli::commands::run::launch::Shell;
  let shell = |name: &str| Shell {
    program: name.into(),
    name: name.into(),
  };
  assert_eq!(shell("cmd").variable("SSH_KEY"), r#""%SSH_KEY%""#);
  assert_eq!(shell("sh").variable("SSH_KEY"), r#""$SSH_KEY""#);
}

fn launch_error(
  command: &[&str],
  script: Option<&str>,
  mount: &[&str],
) -> String {
  use app::cli::commands::run::launch;
  launch::resolve(
    command.iter().map(|part| part.to_string()).collect(),
    script.map(str::to_owned),
    &mount.iter().map(|key| key.to_string()).collect::<Vec<_>>(),
    None,
  )
  .unwrap_err()
  .to_string()
}

#[test]
fn launch_takes_one_form_of_command() {
  use app::cli::commands::run::launch::{self, Launch};
  let program = launch::resolve(vec!["npm".into(), "start".into()], None, &[], None).unwrap();
  assert_eq!(program, Launch::Program(vec!["npm".into(), "start".into()]));
  assert_eq!(program.shell_name(), None);

  // The string reaches the shell exactly as typed, `$NAME` and all.
  let script =
    r#"curl -H "Authorization: Bearer $API_TOKEN" https://api.internal/health && echo {a,b}"#;
  let shell = launch::resolve(Vec::new(), Some(script.into()), &[], None).unwrap();
  let Launch::Shell { script: kept, .. } = &shell else {
    panic!("expected a shell launch, got {shell:?}");
  };
  assert_eq!(kept, script);
  assert_eq!(
    shell.shell_name(),
    Some(if cfg!(windows) { "cmd" } else { "sh" })
  );

  assert_eq!(
    launch_error(&["npm", "start"], Some("npm start"), &[]),
    "use --command or a command after --, not both."
  );
  for blank in ["", "   ", "\t\n"] {
    assert_eq!(
      launch_error(&[], Some(blank), &[]),
      "--command needs a command, such as --command 'npm start'.",
      "{blank:?}"
    );
  }
}

#[cfg(unix)]
#[test]
fn launch_picks_a_known_shell_and_falls_back_to_sh() {
  use app::cli::commands::run::launch::{Shell, shell_from};
  use std::ffi::OsStr;
  let shell = |value: &str| shell_from(Some(OsStr::new(value)));
  let named = |program: &str, name: &str| Shell {
    program: program.into(),
    name: name.into(),
  };
  for name in ["bash", "dash", "zsh", "fish", "ksh", "csh", "tcsh"] {
    let path = format!("/usr/local/bin/{name}");
    assert_eq!(shell(&path), named(&path, name));
  }
  assert_eq!(shell("/bin/zsh"), named("/bin/zsh", "zsh"));
  // Doppler's rule: the path has to end in `/<shell>`.
  for other in [
    "zsh",
    "/opt/other",
    "/bin/zsh5",
    "/bin/zsh/",
    "/bin/pwsh",
    "",
  ] {
    assert_eq!(shell(other), named("sh", "sh"), "{other:?}");
  }
  assert_eq!(shell_from(None), named("sh", "sh"));
  {
    use std::os::unix::ffi::OsStrExt;
    assert_eq!(
      shell_from(Some(OsStr::from_bytes(b"/bin/\xffzsh"))),
      named("sh", "sh")
    );
  }
}

#[test]
fn under_cmd_a_dollar_braced_mounted_key_is_refused_too() {
  use app::cli::commands::run::launch::{Shell, bare_placeholder};
  let cmd = Shell {
    program: "cmd".into(),
    name: "cmd".into(),
  };

  assert_eq!(
    bare_placeholder(r#"type "${SSH_KEY}""#, &["SSH_KEY".into()], &cmd),
    Some("SSH_KEY")
  );
}

#[test]
fn launch_refuses_a_bare_mounted_placeholder_and_keeps_shell_braces() {
  use app::cli::commands::run::launch::{self, Launch};
  // The hint is written for the shell that runs --command here.
  let variable = if cfg!(windows) {
    r#""%SSH_KEY%""#
  } else {
    r#""$SSH_KEY""#
  };
  assert_eq!(
    launch_error(
      &[],
      Some("ssh -i {SSH_KEY} root@203.0.113.10"),
      &["TLS_CERT", "SSH_KEY"]
    ),
    format!(
      "--command doesn't replace {{SSH_KEY}}. Write {variable} instead; it holds the file's path."
    )
  );
  // The first bare key in --mount order is the one named.
  assert!(
    launch_error(
      &[],
      Some("cat {SSH_KEY} {TLS_CERT}"),
      &["TLS_CERT", "SSH_KEY"]
    )
    .contains("{TLS_CERT}")
  );
  // A bare one after a braced one is still caught.
  assert!(
    launch_error(&[], Some(r#"cat "${SSH_KEY}" {SSH_KEY}"#), &["SSH_KEY"]).contains("{SSH_KEY}")
  );

  let mount = vec!["SSH_KEY".to_string()];
  let mut scripts = vec![
    r#"ssh -i "$SSH_KEY" root@203.0.113.10"#,
    "echo {a,b} {OTHER} {SSH_KEY_2}",
    "{ cat \"$SSH_KEY\"; }",
  ];
  // cmd, the shell on Windows, doesn't expand ${KEY}.
  if cfg!(unix) {
    scripts.push(r#"ssh -i "${SSH_KEY}" root@203.0.113.10"#);
  }
  for script in scripts {
    let launch = launch::resolve(Vec::new(), Some(script.into()), &mount, None).unwrap();
    assert!(matches!(launch, Launch::Shell { .. }), "{script}");
  }
  // Without --mount there is nothing to check, and the arguments form keeps
  // its own {KEY} replacement.
  launch::resolve(Vec::new(), Some("echo {SSH_KEY}".into()), &[], None).unwrap();
  launch::resolve(
    vec!["ssh".into(), "-i".into(), "{SSH_KEY}".into()],
    None,
    &mount,
    None,
  )
  .unwrap();
}

#[cfg(unix)]
#[test]
fn launch_builds_the_program_or_the_shell_command() {
  use app::cli::commands::run::launch::{self, Launch};
  use std::collections::HashMap;
  use std::ffi::OsStr;
  let paths = HashMap::from([("SSH_KEY", "/run/dopbase/SSH_KEY/id".to_string())]);
  let parts = |command: &tokio::process::Command| {
    let command = command.as_std();
    let mut parts = vec![command.get_program().to_string_lossy().into_owned()];
    parts.extend(
      command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned()),
    );
    parts
  };

  let program = Launch::Program(vec!["ssh".into(), "-i".into(), "{SSH_KEY}".into()]);
  let (name, command) = program.command(&paths).unwrap();
  assert_eq!(name, "ssh");
  assert_eq!(parts(&command), ["ssh", "-i", "/run/dopbase/SSH_KEY/id"]);

  // A shell string is never run through {KEY} replacement.
  let script = r#"cat "${SSH_KEY}" && echo {SSH_KEY}"#;
  let shell = launch::resolve(
    Vec::new(),
    Some(script.into()),
    &[],
    Some(OsStr::new("/bin/zsh")),
  )
  .unwrap();
  let (name, command) = shell.command(&paths).unwrap();
  assert_eq!(name, "zsh");
  assert_eq!(parts(&command), ["/bin/zsh", "-c", script]);

  assert!(Launch::Program(Vec::new()).command(&paths).is_err());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_injects_secrets_preserves_child_status_and_never_launches_with_a_revoked_token() {
  use super::support::{Fixture, failure, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture
    .request(
      reqwest::Method::PUT,
      &format!("/api/v1/environments/{id}/secrets/API_KEY"),
      Some(json!({"value":"runtime-private-marker"})),
    )
    .await;
  let created = fixture
    .json(&["token", "create", &id, "--name", "runner"])
    .await;
  let token = created["plaintextToken"].as_str().unwrap();
  // The saved default belongs to people; a runner token runs its own
  // environment without a reference.
  fixture.json(&["env", "create", "fixture/staging"]).await;
  fixture.json(&["env", "default", "fixture/staging"]).await;
  let mut command = fixture.command();
  command
    .env("API_KEY", "incorrect-parent-value")
    .env("INHERITED_TEST_VALUE", "kept");
  command.env("DOPBASE_TOKEN", token).args(["run","--","sh","-c",
    r#"[ "$API_KEY" = runtime-private-marker ] && [ "$INHERITED_TEST_VALUE" = kept ] || exit 41; printf child-ok; exit 23"#]);
  let result = output(command, None).await;
  assert_eq!(result.status.code(), Some(23));
  assert_eq!(result.stdout, b"child-ok");
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(!stderr.contains("runtime-private-marker"));
  // CI logs get the count and source, not the token's environment.
  assert!(stderr.contains("source=live"), "{stderr}");
  assert!(!stderr.contains("fixture/"), "{stderr}");
  assert!(!stderr.contains(&id), "{stderr}");
  // A signed-in person still sees where the values came from.
  let mut command = fixture.command();
  command.args(["run", &id, "--", "true"]);
  let result = output(command, None).await;
  assert!(result.status.success());
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(
    stderr.contains(&format!("Dopbase: fixture/local ({id})")),
    "{stderr}"
  );
  fixture
    .json(&["token", "revoke", created["token"]["id"].as_str().unwrap()])
    .await;
  let marker = fixture.directory.path().join("child-was-started");
  let mut command = fixture.command();
  command
    .env("DOPBASE_TOKEN", token)
    .env("DOPBASE_CHILD_MARKER", &marker)
    .args([
      "run",
      &id,
      "--",
      "sh",
      "-c",
      r#"printf started > "$DOPBASE_CHILD_MARKER""#,
    ]);
  let result = output(command, None).await;
  failure(
    &result,
    "the token in DOPBASE_TOKEN is invalid, expired or revoked",
  );
  assert!(
    !marker.exists(),
    "run started its child after authentication failed"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_with_a_runner_token_refuses_another_environment_before_the_child_starts() {
  use super::support::{Fixture, failure, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "create", "fixture/staging"]).await;
  let created = fixture
    .json(&["token", "create", &id, "--name", "runner"])
    .await;
  let token = created["plaintextToken"].as_str().unwrap();
  let marker = fixture.directory.path().join("child-was-started");
  for (argument, variable) in [
    (Some("fixture/staging"), None),
    (None, Some("fixture/staging")),
  ] {
    let mut command = fixture.command();
    command
      .env("DOPBASE_TOKEN", token)
      .env("DOPBASE_CHILD_MARKER", &marker)
      .arg("run");
    if let Some(variable) = variable {
      command.env("DOPBASE_ENV", variable);
    }
    command.args(argument).args([
      "--",
      "sh",
      "-c",
      r#"printf started > "$DOPBASE_CHILD_MARKER""#,
    ]);
    let result = output(command, None).await;
    failure(&result, "The runner token cannot access fixture/staging.");
    assert!(
      !String::from_utf8_lossy(&result.stderr).contains("fixture/local"),
      "the refusal named the token's environment"
    );
    assert!(
      !marker.exists(),
      "run started its child for another environment"
    );
  }

  let mut command = fixture.command();
  command
    .env("DOPBASE_TOKEN", token)
    .args(["run", "fixture/local", "--", "true"]);
  assert!(output(command, None).await.status.success());
}

use app::cli::commands::{SelectionOptions, select};
use app::models::SecretInput;

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_command_runs_a_shell_string_with_the_secrets() {
  use super::support::{Fixture, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  for (key, value) in [
    ("API_KEY", "runtime-private-marker"),
    ("SHELL", "/bin/false"),
  ] {
    fixture
      .request(
        reqwest::Method::PUT,
        &format!("/api/v1/environments/{id}/secrets/{key}"),
        Some(json!({ "value": value })),
      )
      .await;
  }
  // A stand-in zsh: the banner names it, and it runs the string with sh.
  let bin = fixture.directory.path().join("bin");
  fs::create_dir(&bin).unwrap();
  let zsh = bin.join("zsh");
  fs::write(&zsh, "#!/bin/sh\nexec /bin/sh \"$@\"\n").unwrap();
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&zsh, fs::Permissions::from_mode(0o755)).unwrap();
  }
  // The stored SHELL reaches the command like any secret, but the shell
  // came from Dopbase's own environment.
  let script = r#"[ "$API_KEY" = runtime-private-marker ] || exit 41
[ "$SHELL" = /bin/false ] || exit 42
[ -z "$DOPBASE_TOKEN" ] || exit 43
printf ok | tr a-z A-Z && exit 23"#;
  let mut command = fixture.command();
  command.env("SHELL", &zsh).args(["run", &id, "-c", script]);
  let result = output(command, None).await;
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert_eq!(result.status.code(), Some(23), "{stderr}");
  assert_eq!(result.stdout, b"OK");
  assert!(
    stderr.contains(&format!(
      "({id}) on {}, from argument, 2 key(s), source=live, shell=zsh",
      fixture.url
    )),
    "{stderr}"
  );
  // The string can hold a token typed in by hand, so it never shows.
  assert!(!stderr.contains("tr a-z"), "{stderr}");
  assert!(!stderr.contains("runtime-private-marker"), "{stderr}");

  for shell in [None, Some("/opt/other/zsh5")] {
    let mut command = fixture.command();
    match shell {
      Some(shell) => command.env("SHELL", shell),
      None => command.env_remove("SHELL"),
    };
    command.args(["run", &id, "--command", script]);
    let result = output(command, None).await;
    let stderr = String::from_utf8_lossy(&result.stderr);
    assert_eq!(result.status.code(), Some(23), "{shell:?}: {stderr}");
    assert!(stderr.contains("shell=sh"), "{stderr}");
  }

  // A runner token's banner still leaves out its environment.
  let created = fixture
    .json(&["token", "create", &id, "--name", "runner"])
    .await;
  let token = created["plaintextToken"].as_str().unwrap();
  let mut command = fixture.command();
  command
    .env_remove("SHELL")
    .env("DOPBASE_TOKEN", token)
    .args(["run", "-c", script]);
  let result = output(command, None).await;
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert_eq!(result.status.code(), Some(23), "{stderr}");
  assert!(
    stderr.contains(&format!(
      "Dopbase: 2 key(s) on {}, source=live, shell=sh",
      fixture.url
    )),
    "{stderr}"
  );
  assert!(!stderr.contains(&id), "{stderr}");

  // A run without --command keeps its banner as it was.
  let mut command = fixture.command();
  command.args(["run", &id, "--", "true"]);
  let result = output(command, None).await;
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(result.status.success(), "{stderr}");
  assert!(stderr.contains("source=live\n"), "{stderr}");
  assert!(!stderr.contains("shell="), "{stderr}");
}

/// An environment holding `API_KEY`, for the Windows run tests.
#[cfg(windows)]
async fn windows_fixture() -> (super::support::Fixture, String) {
  let fixture = super::support::Fixture::new().await;
  let id = fixture.environment().await;
  fixture
    .request(
      reqwest::Method::PUT,
      &format!("/api/v1/environments/{id}/secrets/API_KEY"),
      Some(json!({ "value": "runtime-private-marker" })),
    )
    .await;
  (fixture, id)
}

// Node installs `npm`, `npx` and `yarn` as `.cmd` scripts, which Windows
// only finds through PATHEXT.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn run_on_windows_starts_a_cmd_script_by_name_and_returns_its_exit_code() {
  use super::support::output;
  let (fixture, id) = windows_fixture().await;
  let bin = fixture.directory.path().join("bin");
  fs::create_dir(&bin).unwrap();
  fs::write(bin.join("tool.cmd"), "@echo %API_KEY%\r\n@exit /b 23\r\n").unwrap();
  let inherited = std::env::var_os("PATH").unwrap_or_default();
  let path =
    std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&inherited))).unwrap();

  let mut command = fixture.command();
  command.env("PATH", path).args(["run", &id, "--", "tool"]);
  let result = output(command, None).await;

  let stderr = String::from_utf8_lossy(&result.stderr);
  assert_eq!(result.status.code(), Some(23), "{stderr}");
  assert_eq!(
    String::from_utf8_lossy(&result.stdout).trim(),
    "runtime-private-marker"
  );
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn run_command_on_windows_runs_the_string_with_cmd() {
  use super::support::output;
  let (fixture, id) = windows_fixture().await;

  let mut command = fixture.command();
  command.args(["run", &id, "-c", "echo %API_KEY%& exit /b 24"]);
  let result = output(command, None).await;

  let stderr = String::from_utf8_lossy(&result.stderr);
  assert_eq!(result.status.code(), Some(24), "{stderr}");
  assert_eq!(
    String::from_utf8_lossy(&result.stdout).trim(),
    "runtime-private-marker"
  );
  assert!(stderr.contains("shell=cmd"), "{stderr}");
}

/// TEMP points outside the user profile, as on a CI runner using
/// `C:\Temp`, so the folder for mounted secrets is one Dopbase creates.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_mounted_run_on_windows_removes_its_files_after_the_command() {
  use super::support::output;
  let (fixture, id) = windows_fixture().await;
  let temp = fixture.directory.path().join("temp");
  fs::create_dir(&temp).unwrap();
  let reported = fixture.directory.path().join("mounted-path.txt");

  let mut command = fixture.command();
  command.env("TEMP", &temp).env("TMP", &temp).args([
    "run",
    &id,
    "--mount",
    "API_KEY",
    "-c",
    &format!(
      "type \"%API_KEY%\"& echo %API_KEY%>\"{}\"",
      reported.display()
    ),
  ]);
  let result = output(command, None).await;

  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(result.status.success(), "{stderr}");
  assert_eq!(
    String::from_utf8_lossy(&result.stdout).trim(),
    "runtime-private-marker"
  );
  let mounted = PathBuf::from(fs::read_to_string(&reported).unwrap().trim());
  assert!(mounted.starts_with(&temp), "{}", mounted.display());
  assert!(!mounted.exists(), "{} was left behind", mounted.display());
  assert!(app::utils::private_file::is_private_dir(&temp.join("dopbase-run")).unwrap());
}

/// The job object ends the command and what it started when Dopbase is
/// killed, so nothing keeps reading the secrets.
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_command_ends_with_dopbase_on_windows() {
  use std::time::{Duration, Instant};
  let (fixture, id) = windows_fixture().await;
  let pid_file = fixture.directory.path().join("pid.txt");

  let mut command = fixture.command();
  command
    .args([
      "run",
      &id,
      "--mount",
      "API_KEY",
      "--",
      "powershell",
      "-NoProfile",
      "-Command",
      &format!(
        "$PID | Set-Content -NoNewline '{}'; Start-Sleep 60",
        pid_file.display()
      ),
    ])
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null());
  let mut dopbase = command.spawn().unwrap();
  let started = Instant::now();
  let pid = loop {
    if let Some(pid) = fs::read_to_string(&pid_file)
      .ok()
      .filter(|text| !text.is_empty())
    {
      break pid;
    }
    assert!(
      started.elapsed() < Duration::from_secs(30),
      "the command never started"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
  };

  dopbase.kill().unwrap();
  dopbase.wait().unwrap();

  let running = || {
    let list = std::process::Command::new("tasklist")
      .args(["/FI", &format!("PID eq {pid}"), "/NH"])
      .output()
      .unwrap();
    String::from_utf8_lossy(&list.stdout).contains(&pid)
  };
  let killed = Instant::now();
  while running() {
    assert!(
      killed.elapsed() < Duration::from_secs(10),
      "the command kept running after Dopbase was killed"
    );
    tokio::time::sleep(Duration::from_millis(100)).await;
  }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_command_flag_mistakes_stop_before_sign_in() {
  use super::support::{Fixture, failure, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let marker = fixture.directory.path().join("child-was-started");
  let touch = format!("touch {}", marker.display());
  // No credential at all: each mistake is caught before Dopbase would ask
  // for one.
  for (arguments, expected) in [
    (
      vec![
        "run",
        &id,
        "-c",
        &touch,
        "--",
        "touch",
        marker.to_str().unwrap(),
      ],
      "use --command or a command after --, not both.",
    ),
    (
      vec!["run", &id, "-c", ""],
      "--command needs a command, such as --command 'npm start'.",
    ),
    (vec!["run", &id, "-c", "  "], "--command needs a command"),
    (
      vec![
        "run",
        &id,
        "--mount",
        "SSH_KEY",
        "-c",
        "ssh -i {SSH_KEY} host",
      ],
      r#"--command doesn't replace {SSH_KEY}. Write "$SSH_KEY" instead; it holds the file's path."#,
    ),
  ] {
    let mut command = super::support::command(&fixture.directory.path().join("signed-out"));
    command.arg("--server").arg(&fixture.url).args(&arguments);
    let result = output(command, None).await;
    assert_eq!(result.status.code(), Some(1), "{arguments:?}");
    failure(&result, expected);
    assert!(
      !String::from_utf8_lossy(&result.stderr).contains("authentication"),
      "{arguments:?}"
    );
  }
  assert!(!marker.exists());
}

fn entries(keys: &[&str]) -> Vec<SecretInput> {
  keys
    .iter()
    .map(|key| SecretInput {
      key: (*key).into(),
      value: format!("{key}-value-marker"),
    })
    .collect()
}

fn injected(selection: &app::cli::commands::Selection) -> Vec<&str> {
  selection
    .inject
    .iter()
    .map(|entry| entry.key.as_str())
    .collect()
}

#[test]
fn select_keeps_every_ordinary_key_without_options() {
  let selection = select(
    entries(&["API_KEY", "DATABASE_URL"]),
    &SelectionOptions::default(),
    |_| true,
  )
  .unwrap();
  assert_eq!(injected(&selection), ["API_KEY", "DATABASE_URL"]);
  assert!(selection.skipped.is_empty() && selection.preserved.is_empty());
}

#[test]
fn select_only_filters_and_stops_on_missing_keys_unless_allowed() {
  let options = SelectionOptions {
    only: vec!["API_KEY".into(), "OPTIONAL_KEY".into(), "ZETA_KEY".into()],
    ..Default::default()
  };
  let error = select(entries(&["API_KEY", "DATABASE_URL"]), &options, |_| false)
    .unwrap_err()
    .to_string();
  assert!(error.contains("OPTIONAL_KEY, ZETA_KEY"), "{error}");
  assert!(error.contains("--allow-missing"), "{error}");

  let options = SelectionOptions {
    allow_missing: true,
    ..options
  };
  let selection = select(entries(&["API_KEY", "DATABASE_URL"]), &options, |_| false).unwrap();
  assert_eq!(injected(&selection), ["API_KEY"]);
  assert_eq!(selection.missing, ["OPTIONAL_KEY", "ZETA_KEY"]);
}

#[test]
fn select_skips_reserved_names_even_when_requested() {
  let stored = entries(&[
    "DOPBASE_TOKEN",
    "DOPBASE_SERVER",
    "DOPBASE_URL",
    "DOPBASE_ENV",
    "DOPBASE_DATA_DIR",
    "DOPBASE_SECRETS_PATH",
    "PATH",
    "HOME",
    "PS2",
    "XDG_CONFIG_HOME",
    "LC_ALL",
    "DOPBASE_PORT",
    "SHELL",
    "API_KEY",
  ]);
  let selection = select(stored.clone(), &SelectionOptions::default(), |_| false).unwrap();
  assert_eq!(injected(&selection), ["DOPBASE_PORT", "SHELL", "API_KEY"]);
  assert_eq!(selection.skipped.len(), 11);
  assert!(
    selection
      .skipped
      .iter()
      .all(|name| !name.contains("value-marker"))
  );

  let options = SelectionOptions {
    only: vec!["DOPBASE_TOKEN".into(), "PATH".into()],
    ..Default::default()
  };
  let selection = select(stored, &options, |_| false).unwrap();
  assert!(selection.inject.is_empty());
  assert!(selection.missing.is_empty());
  assert_eq!(selection.skipped, ["DOPBASE_TOKEN", "PATH"]);
}

#[test]
fn select_preserves_only_named_keys_the_parent_defines() {
  let options = SelectionOptions {
    preserve_env: vec!["PORT".into(), "LOG_LEVEL".into(), "UNSTORED".into()],
    ..Default::default()
  };
  let selection = select(
    entries(&["PORT", "LOG_LEVEL", "API_KEY"]),
    &options,
    |key| key == "PORT" || key == "API_KEY",
  )
  .unwrap();
  assert_eq!(injected(&selection), ["LOG_LEVEL", "API_KEY"]);
  assert_eq!(selection.preserved, ["PORT"]);
}

#[test]
fn select_blocks_code_loading_names_unless_only_names_them() {
  // `zsh -c` reads `$ZDOTDIR/.zshenv`, so `run --command` under zsh would
  // load code from a folder a stored secret named.
  let stored = entries(&[
    "NODE_OPTIONS",
    "LD_PRELOAD",
    "ZDOTDIR",
    "HOSTNAME",
    "API_KEY",
  ]);
  let selection = select(stored.clone(), &SelectionOptions::default(), |_| false).unwrap();
  assert_eq!(injected(&selection), ["HOSTNAME", "API_KEY"]);
  assert_eq!(selection.blocked, ["NODE_OPTIONS", "LD_PRELOAD", "ZDOTDIR"]);
  assert_eq!(selection.dangerous, ["HOSTNAME"]);

  let options = SelectionOptions {
    only: vec!["API_KEY".into(), "NODE_OPTIONS".into(), "ZDOTDIR".into()],
    ..Default::default()
  };
  let selection = select(stored.clone(), &options, |_| false).unwrap();
  assert_eq!(injected(&selection), ["NODE_OPTIONS", "ZDOTDIR", "API_KEY"]);
  assert!(selection.blocked.is_empty());
  assert_eq!(selection.dangerous, ["NODE_OPTIONS", "ZDOTDIR"]);

  let options = SelectionOptions {
    only: vec!["API_KEY".into(), "LD_PRELOAD".into()],
    preserve_env: vec!["LD_PRELOAD".into()],
    ..Default::default()
  };
  let selection = select(stored, &options, |_| true).unwrap();
  assert_eq!(injected(&selection), ["API_KEY"]);
  assert_eq!(selection.preserved, ["LD_PRELOAD"]);
  assert!(selection.dangerous.is_empty() && selection.blocked.is_empty());
}

// Security audit N4: these names make Git, SSH or a pager run a command
// with no file on disk, so a stored secret could run code on CI.
#[test]
fn select_blocks_names_that_make_tools_run_commands() {
  let stored = entries(&[
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_KEY_0",
    "GIT_CONFIG_VALUE_0",
    "GIT_SSH_COMMAND",
    "GIT_ASKPASS",
    "SSH_ASKPASS",
    "PAGER",
    "GIT_PAGER",
    "EDITOR",
    "VISUAL",
    "PYTHONPATH",
    "API_KEY",
  ]);
  let selection = select(stored.clone(), &SelectionOptions::default(), |_| false).unwrap();
  assert_eq!(injected(&selection), ["API_KEY"]);
  assert_eq!(selection.blocked.len(), 11);
  assert!(
    selection
      .blocked
      .iter()
      .any(|key| key == "GIT_CONFIG_COUNT")
  );

  // `--only` still lets a person who means it pass one through, with a
  // warning.
  let options = SelectionOptions {
    only: vec!["API_KEY".into(), "EDITOR".into()],
    ..Default::default()
  };
  let selection = select(stored, &options, |_| false).unwrap();
  assert_eq!(injected(&selection), ["EDITOR", "API_KEY"]);
  assert_eq!(selection.dangerous, ["EDITOR"]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_filters_secrets_before_the_child_starts() {
  use super::support::{Fixture, failure, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  for (key, value) in [
    ("API_KEY", "api-private-marker"),
    ("DATABASE_URL", "database-private-marker"),
    ("OTHER_KEY", "other-private-marker"),
    ("PORT", "stored-port-marker"),
    ("DOPBASE_URL", "stored-url-marker"),
    ("PATH", "stored-path-marker"),
    ("NODE_OPTIONS", "--stored-node-marker"),
  ] {
    fixture
      .request(
        reqwest::Method::PUT,
        &format!("/api/v1/environments/{id}/secrets/{key}"),
        Some(json!({ "value": value })),
      )
      .await;
  }
  let created = fixture
    .json(&["token", "create", &id, "--name", "runner"])
    .await;
  let token = created["plaintextToken"].as_str().unwrap();
  let assert_private = |stderr: &[u8]| {
    let stderr = String::from_utf8_lossy(stderr);
    assert!(!stderr.contains("private-marker"), "{stderr}");
    assert!(!stderr.contains("stored-"), "{stderr}");
  };

  // Repeated and comma-separated --only select exactly those keys.
  let mut command = fixture.command();
  command.env("DOPBASE_TOKEN", token).args([
    "run", &id, "--only", "API_KEY", "--only", "DATABASE_URL,NODE_OPTIONS", "--", "sh", "-c",
    r#"[ "$API_KEY" = api-private-marker ] && [ -n "$DATABASE_URL" ] && [ -z "${OTHER_KEY+x}" ] && [ -z "${PORT+x}" ] || exit 41; printf child-ok; exit 23"#,
  ]);
  let result = output(command, None).await;
  assert_eq!(result.status.code(), Some(23));
  assert_eq!(result.stdout, b"child-ok");
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(stderr.contains("3 of 7 key(s)"), "{stderr}");
  assert!(
    stderr.contains("can change how programs load or run: NODE_OPTIONS"),
    "{stderr}"
  );
  assert_private(&result.stderr);

  // A missing --only key stops before the child starts.
  let marker = fixture.directory.path().join("child-was-started");
  let mut command = fixture.command();
  command
    .env("DOPBASE_TOKEN", token)
    .env("DOPBASE_CHILD_MARKER", &marker)
    .args([
      "run",
      &id,
      "--only",
      "API_KEY,OPTIONAL_KEY",
      "--",
      "sh",
      "-c",
      r#"printf started > "$DOPBASE_CHILD_MARKER""#,
    ]);
  let result = output(command, None).await;
  failure(
    &result,
    "--only key(s) not stored in this environment: OPTIONAL_KEY",
  );
  assert!(!marker.exists(), "run started its child with a missing key");

  // --allow-missing warns and runs.
  let mut command = fixture.command();
  command.env("DOPBASE_TOKEN", token).args([
    "run",
    &id,
    "--only",
    "API_KEY,OPTIONAL_KEY",
    "--allow-missing",
    "--",
    "sh",
    "-c",
    r#"[ -n "$API_KEY" ] && [ -z "${OPTIONAL_KEY+x}" ] || exit 41"#,
  ]);
  let result = output(command, None).await;
  assert_eq!(result.status.code(), Some(0));
  assert!(
    String::from_utf8_lossy(&result.stderr).contains("--only key(s) not stored: OPTIONAL_KEY")
  );

  // Preserved keys keep the parent value; reserved names never arrive.
  let mut command = fixture.command();
  command
    .env("DOPBASE_TOKEN", token)
    .env("PORT", "parent-port")
    .env_remove("NODE_OPTIONS")
    .args([
      "run", &id, "--preserve-env", "PORT", "--", "sh", "-c",
      r#"[ "$PORT" = parent-port ] && [ "$PATH" != stored-path-marker ] && [ -z "${DOPBASE_URL+x}" ] && [ -z "${DOPBASE_TOKEN+x}" ] && [ -z "${NODE_OPTIONS+x}" ] && [ -n "$OTHER_KEY" ] || exit 41"#,
    ]);
  let result = output(command, None).await;
  assert_eq!(
    result.status.code(),
    Some(0),
    "{}",
    String::from_utf8_lossy(&result.stderr)
  );
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(
    stderr.contains("skipped reserved name(s): DOPBASE_URL, PATH"),
    "{stderr}"
  );
  assert!(stderr.contains("kept existing value for: PORT"), "{stderr}");
  assert!(
    stderr.contains("can load code into the child: NODE_OPTIONS"),
    "{stderr}"
  );
  assert_private(&result.stderr);

  // Signals that end the child still reach the caller.
  let mut command = fixture.command();
  command
    .env("DOPBASE_TOKEN", token)
    .args(["run", &id, "--", "sh", "-c", "kill -TERM $$"]);
  let result = output(command, None).await;
  use std::os::unix::process::ExitStatusExt;
  assert_eq!(result.status.signal(), Some(15));
}

#[test]
fn select_mount_stops_on_keys_it_cannot_mount() {
  let mount = |keys: &[&str]| SelectionOptions {
    mount: keys.iter().map(|key| (*key).to_owned()).collect(),
    ..Default::default()
  };
  let stored = ["API_KEY", "TLS_CERT", "DOPBASE_TOKEN", "LD_PRELOAD"];

  // A mounted key goes to a file and leaves the content variables.
  let selection = select(entries(&stored[..2]), &mount(&["TLS_CERT"]), |_| false).unwrap();
  assert_eq!(injected(&selection), ["API_KEY"]);
  assert_eq!(selection.mount.len(), 1);
  assert_eq!(selection.mount[0].key, "TLS_CERT");

  for (options, expected) in [
    (
      mount(&["TLS_KEY", "MISSING"]),
      "not stored in this environment: MISSING, TLS_KEY",
    ),
    (
      SelectionOptions {
        only: vec!["API_KEY".into()],
        ..mount(&["TLS_CERT"])
      },
      "left out by --only. Add them to --only: TLS_CERT",
    ),
    (
      SelectionOptions {
        preserve_env: vec!["TLS_CERT".into()],
        ..mount(&["TLS_CERT"])
      },
      "--preserve-env",
    ),
    (
      mount(&["DOPBASE_TOKEN"]),
      "reserved by Dopbase: DOPBASE_TOKEN",
    ),
    (mount(&["LD_PRELOAD"]), "can load code into the child"),
  ] {
    let error = select(entries(&stored), &options, |_| true)
      .unwrap_err()
      .to_string();
    assert!(error.contains(expected), "{error}");
    assert!(error.contains("The child was not started."), "{error}");
  }

  // Named in --only as well, a code-loading name mounts with the warning.
  let options = SelectionOptions {
    only: vec!["LD_PRELOAD".into()],
    ..mount(&["LD_PRELOAD"])
  };
  let selection = select(entries(&stored), &options, |_| false).unwrap();
  assert_eq!(selection.dangerous, ["LD_PRELOAD"]);
  assert_eq!(selection.mount.len(), 1);
  assert!(selection.inject.is_empty());
}

#[test]
fn mount_swaps_placeholders_and_writes_the_original_bytes() {
  use app::cli::commands::run::mount::{file_contents, substitute};
  use app::modules::secrets::model::{FileEncoding, SecretFile};
  use base64::{Engine, engine::general_purpose::STANDARD};
  use std::collections::HashMap;

  let paths = HashMap::from([("SSH_PRIVATE", "/run/x/SSH_PRIVATE".to_owned())]);
  for (argument, expected) in [
    ("{SSH_PRIVATE}", "/run/x/SSH_PRIVATE"),
    (
      "--key={SSH_PRIVATE},{SSH_PRIVATE}",
      "--key=/run/x/SSH_PRIVATE,/run/x/SSH_PRIVATE",
    ),
    ("{{SSH_PRIVATE}}", "{/run/x/SSH_PRIVATE}"),
    // Braces around anything that isn't mounted stay as typed.
    ("{OTHER}", "{OTHER}"),
    ("awk '{print $1}'", "awk '{print $1}'"),
    ("{}", "{}"),
    ("{SSH_PRIVATE", "{SSH_PRIVATE"),
    ("SSH_PRIVATE}", "SSH_PRIVATE}"),
    ("$SSH_PRIVATE", "$SSH_PRIVATE"),
  ] {
    assert_eq!(substitute(argument, &paths), expected, "{argument}");
  }

  let key = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc\n-----END OPENSSH PRIVATE KEY-----";
  // A pasted key gets the final line break ssh insists on.
  assert_eq!(
    *file_contents(key, None).unwrap(),
    format!("{key}\n").into_bytes()
  );
  assert_eq!(
    *file_contents(&format!("{key}\n"), None).unwrap(),
    format!("{key}\n").into_bytes()
  );
  assert_eq!(*file_contents("api-token", None).unwrap(), b"api-token");
  // An uploaded file is written exactly as it was uploaded.
  let text = SecretFile {
    name: "id_ed25519".into(),
    encoding: FileEncoding::Text,
    size: 0,
  };
  assert_eq!(*file_contents(key, Some(&text)).unwrap(), key.as_bytes());
  let binary = SecretFile {
    name: "release.jks".into(),
    encoding: FileEncoding::Base64,
    size: 4,
  };
  assert_eq!(
    *file_contents(&STANDARD.encode([0xfe, 0xed, 0x00, 0x02]), Some(&binary)).unwrap(),
    [0xfe, 0xed, 0x00, 0x02]
  );
}

// Windows has no file modes: there the folder inherits the ACL of the
// user's temporary directory, and only the mode asserts are left out.
#[test]
fn a_mount_folder_is_private_and_a_new_run_sweeps_what_dead_runs_left() {
  use app::cli::commands::run::mount::Session;
  use app::modules::secrets::model::{FileEncoding, SecretFile};
  use base64::{Engine, engine::general_purpose::STANDARD};
  #[cfg(unix)]
  use std::os::unix::fs::PermissionsExt;

  #[cfg(unix)]
  let mode = |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
  let base = TempDir::new().unwrap();
  let root = base.path().join("dopbase-run-test");
  let first = Session::create(&root).unwrap();
  #[cfg(unix)]
  {
    assert_eq!(mode(&root), 0o700);
    assert_eq!(mode(first.path()), 0o700);
  }

  // A plain secret is a file named after its key.
  let plain = first.write("SSH_PRIVATE", None, "value").unwrap();
  assert_eq!(plain, first.path().join("SSH_PRIVATE"));
  #[cfg(unix)]
  assert_eq!(mode(&plain), 0o600);
  assert_eq!(fs::read(&plain).unwrap(), b"value");

  // A file secret keeps its name, in a folder named after its key.
  let keystore = SecretFile {
    name: "release.jks".into(),
    encoding: FileEncoding::Base64,
    size: 3,
  };
  let path = first
    .write("KEYSTORE", Some(&keystore), &STANDARD.encode([1, 0, 255]))
    .unwrap();
  assert_eq!(path, first.path().join("KEYSTORE").join("release.jks"));
  #[cfg(unix)]
  {
    assert_eq!(mode(&path), 0o600);
    assert_eq!(mode(path.parent().unwrap()), 0o700);
  }
  assert_eq!(fs::read(&path).unwrap(), [1, 0, 255]);
  // The same file name under another key lands somewhere else.
  let twin = first
    .write("OTHER_KEYSTORE", Some(&keystore), &STANDARD.encode([9]))
    .unwrap();
  assert_ne!(twin, path);

  // A name that isn't one plain file name can't steer the path. On Windows
  // that includes a drive, a backslash, a `:` stream suffix and a device.
  #[cfg(windows)]
  let windows_only = [
    "..\\escape",
    "a\\b",
    "C:escape",
    "key.pem:hidden",
    "a?b",
    "NUL.pem",
  ]
  .as_slice();
  #[cfg(not(windows))]
  let windows_only: &[&str] = &[];
  let odd_names = ["../escape", "a/b", "..", ""].iter().chain(windows_only);
  for (index, &name) in odd_names.enumerate() {
    let odd = SecretFile {
      name: name.into(),
      encoding: FileEncoding::Text,
      size: 1,
    };
    let key = format!("ODD_{index}");
    let written = first.write(&key, Some(&odd), "x").unwrap();
    assert_eq!(written, first.path().join(&key), "{name}");
  }
  // A key that is a device name can't name the file or its folder there.
  #[cfg(windows)]
  {
    let error = first.write("NUL", None, "x").unwrap_err().to_string();
    assert!(error.contains("NUL is a device name"), "{error}");
  }

  // A run that died left a folder nobody holds. The next run removes it
  // and leaves the folder of a run that is still going.
  let stale = root.join("session-dead");
  fs::create_dir(&stale).unwrap();
  fs::write(stale.join("SSH_PRIVATE"), "left behind").unwrap();
  let second = Session::create(&root).unwrap();
  assert!(!stale.exists(), "the dead run's files were swept");
  assert!(first.path().exists(), "a live run's folder is kept");

  let first_path = first.path().to_owned();
  first.remove().unwrap();
  assert!(!first_path.exists());
  let second_path = second.path().to_owned();
  drop(second);
  assert!(
    !second_path.exists(),
    "dropping a session removes its folder"
  );

  // A folder other users could open is refused. On Windows a plain new
  // folder takes its parent's access list instead of a protected one.
  let open = base.path().join("open");
  fs::create_dir(&open).unwrap();
  #[cfg(unix)]
  fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
  assert!(Session::create(&open).is_err());
  let file = base.path().join("not-a-folder");
  fs::write(&file, "").unwrap();
  assert!(Session::create(&file).is_err());
}

#[cfg(unix)]
const MOUNT_PEM: &str = "-----BEGIN CERTIFICATE-----\nMIIBmount\r\n-----END CERTIFICATE-----\n";
#[cfg(unix)]
const MOUNT_KEYSTORE: [u8; 6] = [0xfe, 0xed, 0xfe, 0xed, 0x00, 0x02];
#[cfg(unix)]
const MOUNT_PASTED_KEY: &str =
  "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaA\n-----END OPENSSH PRIVATE KEY-----";

/// A plain value, a text file, a binary file and a key pasted without its
/// final line break.
#[cfg(unix)]
async fn mount_fixture() -> (super::support::Fixture, String) {
  use base64::{Engine, engine::general_purpose::STANDARD};
  let fixture = super::support::Fixture::new().await;
  let id = fixture.environment().await;
  for (key, body) in [
    ("API_KEY", json!({ "value": "plain-value" })),
    (
      "TLS_CERT",
      json!({ "value": MOUNT_PEM, "file": { "name": "server.pem", "encoding": "text" } }),
    ),
    (
      "KEYSTORE",
      json!({ "value": STANDARD.encode(MOUNT_KEYSTORE), "file": { "name": "release.jks", "encoding": "base64" } }),
    ),
    ("SSH_PRIVATE", json!({ "value": MOUNT_PASTED_KEY })),
  ] {
    fixture
      .request(
        reqwest::Method::PUT,
        &format!("/api/v1/environments/{id}/secrets/{key}"),
        Some(body),
      )
      .await;
  }
  (fixture, id)
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_mounts_secrets_as_private_files_and_removes_them() {
  use super::support::{failure, output};
  let (fixture, id) = mount_fixture().await;
  let directory = fixture.directory.path();
  let expect = |name: &str, bytes: &[u8]| {
    let path = directory.join(name);
    fs::write(&path, bytes).unwrap();
    path
  };
  let pem = expect("expect.pem", MOUNT_PEM.as_bytes());
  let keystore = expect("expect.jks", &MOUNT_KEYSTORE);
  let key = expect("expect.key", format!("{MOUNT_PASTED_KEY}\n").as_bytes());
  // A folder a dead run left behind, in the place this run will use.
  let runtime = directory.join("runtime");
  fs::create_dir(&runtime).unwrap();
  let root = runtime.join(format!("dopbase-run-{}", nix::unistd::geteuid()));
  {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
  }
  let stale = root.join("session-dead");
  fs::create_dir(&stale).unwrap();
  fs::write(stale.join("KEYSTORE"), "left behind").unwrap();

  let script = r#"
[ "$1" = "$TLS_CERT" ] && [ "$2" = "$KEYSTORE" ] || exit 41
cmp -s "$TLS_CERT" "$EXPECT_PEM" || exit 42
cmp -s "$KEYSTORE" "$EXPECT_JKS" || exit 43
cmp -s "$SSH_PRIVATE" "$EXPECT_KEY" || exit 44
case "$KEYSTORE" in */KEYSTORE/release.jks) ;; *) exit 45 ;; esac
case "$TLS_CERT" in */TLS_CERT/server.pem) ;; *) exit 46 ;; esac
[ "$(ls -l "$SSH_PRIVATE" | cut -c1-10)" = "-rw-------" ] || exit 47
[ "$API_KEY" = plain-value ] || exit 48
[ -z "$DOPBASE_TOKEN" ] || exit 49
dirname "$SSH_PRIVATE"
exit 23
"#;
  let mut command = fixture.command();
  command
    .env("XDG_RUNTIME_DIR", &runtime)
    .env("EXPECT_PEM", &pem)
    .env("EXPECT_JKS", &keystore)
    .env("EXPECT_KEY", &key)
    .args([
      "run",
      &id,
      "--mount",
      "TLS_CERT,KEYSTORE",
      "--mount",
      "SSH_PRIVATE",
      "--",
      "sh",
      "-c",
      script,
      "sh",
      "{TLS_CERT}",
      "{KEYSTORE}",
    ]);
  let result = output(command, None).await;
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert_eq!(result.status.code(), Some(23), "{stderr}");
  assert!(stderr.contains("4 key(s), 3 as files"), "{stderr}");
  for value in ["MIIBmount", "b3BlbnNzaA", "plain-value"] {
    assert!(!stderr.contains(value), "{stderr}");
  }
  let session = String::from_utf8(result.stdout).unwrap();
  let session = std::path::Path::new(session.trim());
  assert!(session.starts_with(&root), "{}", session.display());
  assert!(!session.exists(), "the mounted files were removed");
  assert!(!stale.exists(), "the dead run's files were swept");

  // A run that can't mount what was asked never starts the command.
  let marker = directory.join("child-was-started");
  for (arguments, expected) in [
    (
      vec!["--mount", "MISSING"],
      "--mount key(s) not stored in this environment: MISSING",
    ),
    (
      vec!["--only", "API_KEY", "--mount", "TLS_CERT"],
      "left out by --only",
    ),
    (
      vec!["--preserve-env", "TLS_CERT", "--mount", "TLS_CERT"],
      "--preserve-env",
    ),
  ] {
    let mut command = fixture.command();
    command
      .env("XDG_RUNTIME_DIR", &runtime)
      .env("DOPBASE_CHILD_MARKER", &marker)
      .args(["run", &id])
      .args(arguments)
      .args([
        "--",
        "sh",
        "-c",
        r#"printf started > "$DOPBASE_CHILD_MARKER""#,
      ]);
    failure(&output(command, None).await, expected);
    assert!(!marker.exists(), "{expected}: the command was started");
  }

  // A command that can't start still leaves nothing behind.
  let mut command = fixture.command();
  command.env("XDG_RUNTIME_DIR", &runtime).args([
    "run",
    &id,
    "--mount",
    "KEYSTORE",
    "--",
    "/nonexistent/dopbase-test-command",
  ]);
  failure(&output(command, None).await, "failed to start");
  assert_eq!(
    fs::read_dir(&root)
      .unwrap()
      .filter(|entry| entry
        .as_ref()
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with("session-"))
      .count(),
    0
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn run_command_reads_mounted_files_through_their_variables() {
  use super::support::{failure, output};
  let (fixture, id) = mount_fixture().await;
  let directory = fixture.directory.path();
  let pem = directory.join("expect.pem");
  fs::write(&pem, MOUNT_PEM).unwrap();
  let key = directory.join("expect.key");
  fs::write(&key, format!("{MOUNT_PASTED_KEY}\n")).unwrap();
  let runtime = directory.join("runtime");
  fs::create_dir(&runtime).unwrap();
  let root = runtime.join(format!("dopbase-run-{}", nix::unistd::geteuid()));

  // `${KEY}` and `{a,b}` are shell syntax: they reach the shell untouched,
  // and the variables hold the file paths.
  let script = r#"cmp -s "${SSH_PRIVATE}" "$EXPECT_KEY" || exit 41
cmp -s "$TLS_CERT" "$EXPECT_PEM" || exit 42
case "$TLS_CERT" in */TLS_CERT/server.pem) ;; *) exit 43 ;; esac
[ "$API_KEY" = plain-value ] || exit 44
[ "$(echo {a,b})" = "{a,b}" ] || [ "$(echo {a,b})" = "a b" ] || exit 45
dirname "$SSH_PRIVATE" && exit 23"#;
  let mut command = fixture.command();
  command
    .env_remove("SHELL")
    .env("XDG_RUNTIME_DIR", &runtime)
    .env("EXPECT_PEM", &pem)
    .env("EXPECT_KEY", &key)
    .args(["run", &id, "--mount", "SSH_PRIVATE,TLS_CERT", "-c", script]);
  let result = output(command, None).await;
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert_eq!(result.status.code(), Some(23), "{stderr}");
  assert!(
    stderr.contains("4 key(s), 2 as files, source=live, shell=sh"),
    "{stderr}"
  );
  let session = String::from_utf8(result.stdout).unwrap();
  let session = std::path::Path::new(session.trim());
  assert!(session.starts_with(&root), "{}", session.display());
  assert!(!session.exists(), "the mounted files were removed");

  // A bare {KEY} is refused before any file is written or the command runs.
  let marker = directory.join("child-was-started");
  let mut command = fixture.command();
  command
    .env("XDG_RUNTIME_DIR", &runtime)
    .args(["run", &id, "--mount", "SSH_PRIVATE", "-c"])
    .arg(format!("touch {}; cat {{SSH_PRIVATE}}", marker.display()));
  let result = output(command, None).await;
  failure(&result, r#"Write "$SSH_PRIVATE" instead"#);
  assert!(!marker.exists());
  assert_eq!(
    mount_sessions(&root),
    Vec::<String>::new(),
    "mounted files left behind"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_signal_reaches_the_mounted_command_and_the_files_still_go() {
  use nix::sys::signal::{Signal, kill};
  use nix::unistd::Pid;
  use std::process::Stdio;
  let (fixture, id) = mount_fixture().await;
  let runtime = fixture.directory.path().join("runtime");
  fs::create_dir(&runtime).unwrap();
  let marker = fixture.directory.path().join("mounted-at");
  let mut command = tokio::process::Command::from(fixture.command());
  command
    .kill_on_drop(true)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::null())
    .env("XDG_RUNTIME_DIR", &runtime)
    .env("DOPBASE_CHILD_MARKER", &marker)
    .args([
      "run",
      &id,
      "--mount",
      "KEYSTORE",
      "--",
      "sh",
      "-c",
      // `exec` makes sleep the command itself, so the signal ends it.
      r#"printf %s "$KEYSTORE" > "$DOPBASE_CHILD_MARKER"; exec sleep 30"#,
    ]);
  let mut child = command.spawn().unwrap();
  let mounted = tokio::time::timeout(std::time::Duration::from_secs(15), async {
    loop {
      if let Ok(path) = fs::read_to_string(&marker)
        && !path.is_empty()
      {
        return PathBuf::from(path);
      }
      tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
  })
  .await
  .expect("the mounted command never started");
  assert_eq!(fs::read(&mounted).unwrap(), MOUNT_KEYSTORE);

  kill(
    Pid::from_raw(i32::try_from(child.id().unwrap()).unwrap()),
    Signal::SIGTERM,
  )
  .unwrap();
  let status = tokio::time::timeout(std::time::Duration::from_secs(15), child.wait())
    .await
    .expect("dopbase did not exit after the stop signal")
    .unwrap();
  // 128 plus SIGTERM, as a shell reports a command ended by a signal.
  assert_eq!(status.code(), Some(143));
  assert!(!mounted.exists(), "the mounted file was removed");
  assert!(!mounted.parent().unwrap().parent().unwrap().exists());
}

/// Starts `dopbase` the way CI, `docker` or systemd do: no controlling
/// terminal, its own session.
#[cfg(unix)]
fn without_a_terminal(command: std::process::Command) -> tokio::process::Command {
  use std::os::unix::process::CommandExt;
  use std::process::Stdio;
  let mut command = command;
  // SAFETY: setsid is async-signal-safe and touches no Rust state.
  unsafe {
    command.pre_exec(|| {
      nix::unistd::setsid().map_err(std::io::Error::from)?;
      Ok(())
    });
  }
  let mut command = tokio::process::Command::from(command);
  command
    .kill_on_drop(true)
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped());
  command
}

/// Waits until `path` holds a pid and returns it.
#[cfg(unix)]
async fn pid_in(path: &std::path::Path) -> nix::unistd::Pid {
  tokio::time::timeout(std::time::Duration::from_secs(15), async {
    loop {
      if let Ok(text) = fs::read_to_string(path)
        && let Ok(pid) = text.trim().parse::<i32>()
      {
        return nix::unistd::Pid::from_raw(pid);
      }
      tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
  })
  .await
  .expect("the chain step never started")
}

/// Whether `pid` is gone, waiting a moment for it to be reaped.
#[cfg(unix)]
async fn ended(pid: nix::unistd::Pid) -> bool {
  for _ in 0..100 {
    if nix::sys::signal::kill(pid, None).is_err() {
      return true;
    }
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
  }
  false
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn in_a_terminal_the_command_keeps_dopbase_s_process_group() {
  use super::support::terminal::Terminal;
  use nix::sys::signal::{Signal, kill};
  use nix::unistd::Pid;
  let (_mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let runtime = directory.path().join("runtime");
  fs::create_dir(&runtime).unwrap();
  // The shell shares the group of its parent, Dopbase, so the terminal's
  // Ctrl-C, resizes and job control reach it as they always did.
  let script = r#"[ "$(ps -o pgid= -p $$)" = "$(ps -o pgid= -p $PPID)" ] || exit 40
printf child-ready; sleep 30"#;
  let mut command = command_for(&directory, &url);
  command
    .env_remove("SHELL")
    .env("XDG_RUNTIME_DIR", &runtime)
    .args(["run", "env_01CACHE", "--mount", "API_TOKEN", "-c", script]);
  let mut terminal = Terminal::new(command);
  terminal.reply("child-ready", "");
  // A stop sent to Dopbase alone is still passed on, and the files go.
  kill(
    Pid::from_raw(i32::try_from(terminal.id()).unwrap()),
    Signal::SIGTERM,
  )
  .unwrap();
  assert_eq!(
    terminal.finish().code(),
    Some(143),
    "{}",
    terminal.transcript
  );
  let root = runtime.join(format!("dopbase-run-{}", nix::unistd::geteuid()));
  assert_eq!(mount_sessions(&root), Vec::<String>::new());
  task.abort();
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_stop_signal_outside_a_terminal_reaches_every_step_of_a_chain() {
  use nix::sys::signal::{Signal, kill};
  use nix::unistd::Pid;
  let (fixture, id) = mount_fixture().await;
  let directory = fixture.directory.path();
  let runtime = directory.join("runtime");
  fs::create_dir(&runtime).unwrap();
  let root = runtime.join(format!("dopbase-run-{}", nix::unistd::geteuid()));
  // `&& true` keeps the outer shell waiting on the step, the way
  // `npm run migrate && npm start` does. The step writes its own pid.
  let chain = r#"sh -c 'echo $$ > "$STEP_PID"; exec sleep 30' && true"#;
  for (case, flags, signal, code) in [
    ("-c", vec!["-c", chain], Signal::SIGTERM, 143),
    ("-c, SIGINT", vec!["-c", chain], Signal::SIGINT, 130),
    (
      "--mount -c",
      vec!["--mount", "SSH_PRIVATE", "-c", chain],
      Signal::SIGTERM,
      143,
    ),
    (
      "--mount -- sh -c",
      vec!["--mount", "SSH_PRIVATE", "--", "sh", "-c", chain],
      Signal::SIGHUP,
      129,
    ),
  ] {
    let step = directory.join(format!("step-{}.pid", case.replace([' ', ','], "-")));
    let mut command = fixture.command();
    command
      .env_remove("SHELL")
      .env("XDG_RUNTIME_DIR", &runtime)
      .env("STEP_PID", &step)
      .args(["run", &id])
      .args(&flags);
    let mut dopbase = without_a_terminal(command).spawn().unwrap();
    let step_pid = pid_in(&step).await;
    let dopbase_pid = Pid::from_raw(i32::try_from(dopbase.id().unwrap()).unwrap());
    assert_ne!(
      nix::unistd::getpgid(Some(step_pid)).unwrap(),
      nix::unistd::getpgid(Some(dopbase_pid)).unwrap(),
      "{case}: the command has a process group of its own"
    );
    kill(
      Pid::from_raw(i32::try_from(dopbase.id().unwrap()).unwrap()),
      signal,
    )
    .unwrap();
    let status = tokio::time::timeout(std::time::Duration::from_secs(15), dopbase.wait())
      .await
      .unwrap_or_else(|_| panic!("{case}: dopbase did not exit after {signal}"))
      .unwrap();
    let step_ended = ended(step_pid).await;
    if !step_ended {
      let _ = kill(step_pid, Signal::SIGKILL);
    }
    assert!(step_ended, "{case}: the chain step outlived {signal}");
    assert_eq!(status.code(), Some(code), "{case}");
    if flags[0] == "--mount" {
      assert_eq!(mount_sessions(&root), Vec::<String>::new(), "{case}");
    }
  }
}

fn cached_entry(
  entries: Vec<app::models::SecretInput>,
  age: chrono::Duration,
) -> app::cli::commands::cache::store::CachedRuntime {
  app::cli::commands::cache::store::CachedRuntime {
    project: "payment-service".into(),
    environment: "development".into(),
    environment_id: "env_01CACHE".into(),
    aliases: vec!["prj_01CACHE/development".into()],
    fetched_at: chrono::Utc::now() - age,
    entries,
    files: Default::default(),
  }
}

fn secret(
  key: &str,
  value: &str,
) -> app::models::SecretInput {
  app::models::SecretInput {
    key: key.into(),
    value: value.into(),
  }
}

/// A client for a server that is down, with `runtime` cached for
/// `payment-service/development`.
fn offline_with(
  directory: &TempDir,
  runtime: &app::cli::commands::cache::store::CachedRuntime,
) -> (ResolvedServer, ApiClient) {
  client_with_cache(directory, "http://127.0.0.1:1", runtime)
}

/// A client for `url`, with `runtime` cached for
/// `payment-service/development`.
fn client_with_cache(
  directory: &TempDir,
  url: &str,
  runtime: &app::cli::commands::cache::store::CachedRuntime,
) -> (ResolvedServer, ApiClient) {
  let server = make_server(directory, url);
  app::cli::commands::cache::store::save(
    &server,
    TOKEN,
    "login",
    "payment-service/development",
    runtime,
  )
  .unwrap();
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
  (server, api)
}

#[tokio::test]
async fn an_offline_run_reports_the_cache_age_in_its_largest_whole_unit() {
  for (age, expected) in [
    (chrono::Duration::minutes(5), "5m"),
    (chrono::Duration::hours(3), "3h"),
    (chrono::Duration::days(2), "2d"),
  ] {
    let directory = TempDir::new().unwrap();
    let (server, api) = offline_with(&directory, &cached_entry(vec![secret("A", "1")], age));
    let loaded = runtime_cache::load(&server, &api, "payment-service/development")
      .await
      .unwrap();
    match loaded.source {
      RuntimeSource::Cache { age, .. } => assert_eq!(age, expected),
      other => panic!("expected the cache, got {other:?}"),
    }
  }
}

#[tokio::test]
async fn an_offline_run_refuses_cached_entries_that_cannot_be_environment_variables() {
  let too_many = (0..=1_000)
    .map(|index| secret(&format!("KEY_{index}"), "1"))
    .collect();
  let too_large = vec![secret("LARGE", &"x".repeat(2 * 1024 * 1024))];
  for (entries, expected) in [
    (too_many, "maximum number of environment variables"),
    (too_large, "maximum secret collection size"),
    (
      vec![secret("A", "with\0nul")],
      "invalid environment variable value",
    ),
    (
      vec![secret("A", "1"), secret("A", "2")],
      "duplicate environment variable name",
    ),
  ] {
    let directory = TempDir::new().unwrap();
    let (server, api) = offline_with(
      &directory,
      &cached_entry(entries, chrono::Duration::minutes(1)),
    );
    let error = runtime_cache::load(&server, &api, "payment-service/development")
      .await
      .unwrap_err()
      .to_string();
    assert!(error.contains(expected), "{expected}: {error}");
  }
}

#[tokio::test]
async fn an_offline_runner_finds_an_entry_an_older_cli_saved_only_under_its_reference() {
  let directory = TempDir::new().unwrap();
  let (server, api) = offline_with(
    &directory,
    &cached_entry(
      vec![secret("API_TOKEN", SECRET)],
      chrono::Duration::minutes(1),
    ),
  );
  let loaded = runtime_cache::load_runner(&server, &api, Some("payment-service/development"))
    .await
    .unwrap();
  assert_eq!(loaded.source.as_str(), "cache");
  assert_eq!(loaded.entries[0].value, SECRET);
}

#[tokio::test]
async fn an_offline_runner_without_its_own_cache_entry_starts_nothing() {
  let directory = TempDir::new().unwrap();
  let (server, api) = offline_with(
    &directory,
    &cached_entry(
      vec![secret("API_TOKEN", SECRET)],
      chrono::Duration::minutes(1),
    ),
  );
  let error = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap_err();
  let message = format!("{error:#}");
  assert!(
    message.contains("no usable encrypted cache is available for this runner token"),
    "{message}"
  );
}

/// A server whose environment lookup answers `resolved` and whose runtime
/// routes, the old and the runner one, answer `runtime`.
async fn answering(
  resolved: serde_json::Value,
  runtime: serde_json::Value,
) -> (String, tokio::task::JoinHandle<()>) {
  let runner = runtime.clone();
  let router = Router::new()
    .route(
      "/api/v1/environments/resolve",
      get(move || async move { Json(json!({ "data": resolved })) }),
    )
    .route(
      "/api/v1/environments/{id}/secrets/runtime",
      get(move || async move { Json(json!({ "data": runtime })) }),
    )
    .route(
      "/api/v1/runtime/secrets",
      get(move || async move { Json(json!({ "data": runner })) }),
    );
  super::support::serve(router).await
}

#[tokio::test]
async fn a_runtime_answer_that_does_not_describe_the_asked_environment_is_refused() {
  let runtime = |id: &str, project: &str| {
    json!({
      "project": project,
      "environment": "development",
      "environmentId": id,
      "entries": [{"key":"API_TOKEN","value":SECRET}]
    })
  };
  for (resolved, answer, expected) in [
    (
      json!({"id":""}),
      runtime("env_01CACHE", "payment-service"),
      "empty id",
    ),
    (
      json!({"id":"env_01CACHE"}),
      runtime("env_01OTHER", "payment-service"),
      "different environment id",
    ),
    (
      json!({"id":"env_01CACHE"}),
      runtime("env_01CACHE", ""),
      "empty environment metadata",
    ),
  ] {
    let (url, task) = answering(resolved, answer).await;
    let directory = TempDir::new().unwrap();
    let server = make_server(&directory, &url);
    let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
    let error = runtime_cache::load(&server, &api, "payment-service/development")
      .await
      .unwrap_err()
      .to_string();
    task.abort();
    assert!(error.contains(expected), "{expected}: {error}");
  }
}

#[tokio::test]
async fn a_runner_answer_without_its_environment_s_names_is_refused() {
  let (url, task) = answering(
    json!({}),
    json!({
      "projectId": "",
      "project": "payment-service",
      "environment": "development",
      "environmentId": "env_01CACHE",
      "entries": [{"key":"API_TOKEN","value":SECRET}]
    }),
  )
  .await;
  let directory = TempDir::new().unwrap();
  let server = make_server(&directory, &url);
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
  let error = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap_err()
    .to_string();
  task.abort();
  assert!(error.contains("empty environment metadata"), "{error}");
}

#[tokio::test]
async fn a_runner_run_still_gets_live_secrets_when_the_cache_cannot_be_written() {
  let (_mode, url, task) = start_server().await;
  let directory = TempDir::new().unwrap();
  let server = make_server(&directory, &url);
  let (key_path, _, _) = cache_paths(&server);
  fs::write(&key_path, b"invalid").unwrap();
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
  let loaded = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap();
  task.abort();
  assert_eq!(loaded.entries[0].value, SECRET);
  match loaded.source {
    RuntimeSource::Live {
      cache_warning: Some(warning),
    } => assert!(warning.contains("cache was not updated"), "{warning}"),
    other => panic!("expected a live load with a warning, got {other:?}"),
  }
}

/// A raw HTTP answer with `status`, such as `200 OK`, and a JSON body.
fn answer(
  status: &str,
  body: &serde_json::Value,
) -> String {
  let body = body.to_string();
  format!(
    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
    body.len()
  )
}

fn unavailable() -> String {
  answer(
    "503 Service Unavailable",
    &json!({"error": {"SERVER_UNAVAILABLE": "try later"}}),
  )
}

/// `answer` without its last 10 bytes, so the connection closes before the
/// promised length arrives.
fn cut_off(answer: &str) -> String {
  answer[..answer.len() - 10].to_owned()
}

/// What the runner route answers for the cached environment.
fn runner_answer() -> String {
  answer(
    "200 OK",
    &json!({"data": {
      "projectId": "prj_01CACHE",
      "project": "payment-service",
      "environment": "development",
      "environmentId": "env_01CACHE",
      "entries": [{"key":"API_TOKEN","value":"live-value"}]
    }}),
  )
}

/// A server that gives the first request the first of `answers`, the second
/// the second, and so on, repeating the last. Without answers it accepts
/// requests and never answers. Counts the requests it got.
async fn scripted(answers: Vec<String>) -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let url = format!("http://{}", listener.local_addr().unwrap());
  let requests = Arc::new(AtomicUsize::new(0));
  let seen = requests.clone();
  let task = tokio::spawn(async move {
    // Kept open, so an unanswered request waits.
    let mut unanswered = Vec::new();
    while let Ok((mut stream, _)) = listener.accept().await {
      let mut request = Vec::new();
      while !request.ends_with(b"\r\n\r\n") {
        request.push(stream.read_u8().await.unwrap());
      }
      let index = seen.fetch_add(1, Ordering::SeqCst);
      match answers.get(index).or(answers.last()) {
        Some(answer) => {
          stream.write_all(answer.as_bytes()).await.unwrap();
          stream.shutdown().await.unwrap();
        }
        None => unanswered.push(stream),
      }
    }
  });
  (url, requests, task)
}

#[tokio::test]
async fn a_download_that_keeps_getting_cut_off_falls_back_to_the_cache() {
  let (url, _, task) = scripted(vec![cut_off(&runner_answer())]).await;
  let directory = TempDir::new().unwrap();
  let runtime = cached_entry(
    vec![secret("API_TOKEN", SECRET)],
    chrono::Duration::minutes(1),
  );
  let (server, api) = client_with_cache(&directory, &url, &runtime);
  let loaded = runtime_cache::load_runner(&server, &api, Some("payment-service/development"))
    .await
    .unwrap();
  task.abort();
  assert_eq!(loaded.entries[0].value, SECRET);
  match loaded.source {
    RuntimeSource::Cache { reason, .. } => assert_eq!(
      reason,
      format!("The connection to Dopbase at {url} dropped before the full response arrived")
    ),
    other => panic!("expected the cache, got {other:?}"),
  }
}

/// A new client for `url` without a cache.
fn client_without_cache(
  directory: &TempDir,
  url: &str,
) -> (ResolvedServer, ApiClient) {
  let server = make_server(directory, url);
  let api = ApiClient::new(&server, Some(TOKEN.into())).unwrap();
  (server, api)
}

#[tokio::test]
async fn a_server_that_stalls_past_the_limit_is_unavailable_and_not_asked_again() {
  let (url, requests, task) = scripted(Vec::new()).await;
  let directory = TempDir::new().unwrap();
  let (server, api) = client_without_cache(&directory, &url);
  let api = api.with_runtime_timeout(Duration::from_secs(1));
  let error = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap_err()
    .to_string();
  task.abort();
  assert!(error.contains("within 1 second."), "{error}");
  assert!(error.contains("child was not started"), "{error}");
  assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_server_that_stalls_past_the_limit_is_unavailable_and_not_asked_again_for_a_runner() {
  let (url, requests, task) = scripted(Vec::new()).await;
  let directory = TempDir::new().unwrap();
  let (server, api) = client_without_cache(&directory, &url);
  let api = api.with_runtime_timeout(Duration::from_secs(1));
  let error = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap_err()
    .to_string();
  task.abort();
  assert!(error.contains("within 1 second."), "{error}");
  assert!(error.contains("child was not started"), "{error}");
  assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_request_that_runs_out_of_time_is_not_sent_again() {
  // The request's own limit ends it first, well inside the fetch's.
  let (url, requests, task) = scripted(Vec::new()).await;
  let directory = TempDir::new().unwrap();
  let (server, api) = client_without_cache(&directory, &url);
  let api = api.with_timeouts(Duration::from_secs(1), Duration::from_secs(1));
  let error = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap_err()
    .to_string();
  task.abort();
  assert!(error.contains("did not respond within 1 second"), "{error}");
  assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_brief_server_error_still_gets_live_secrets() {
  let (url, _, task) = scripted(vec![
    unavailable(),
    answer("200 OK", &json!({"data": {"id": "env_01CACHE"}})),
    runner_answer(),
  ])
  .await;
  let directory = TempDir::new().unwrap();
  let (server, api) = client_without_cache(&directory, &url);
  let loaded = runtime_cache::load(&server, &api, "payment-service/development")
    .await
    .unwrap();
  task.abort();
  assert_eq!(loaded.source.as_str(), "live");
  assert_eq!(loaded.entries[0].value, "live-value");
}

#[tokio::test]
async fn a_brief_server_error_still_gets_a_runner_its_live_secrets() {
  let (url, _, task) = scripted(vec![unavailable(), runner_answer()]).await;
  let directory = TempDir::new().unwrap();
  let (server, api) = client_without_cache(&directory, &url);
  let loaded = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap();
  task.abort();
  assert_eq!(loaded.source.as_str(), "live");
  assert_eq!(loaded.entries[0].value, "live-value");
}

#[tokio::test]
async fn a_server_that_keeps_failing_is_asked_twice_before_the_cache_is_used() {
  let (url, requests, task) = scripted(vec![unavailable()]).await;
  let directory = TempDir::new().unwrap();
  let runtime = cached_entry(
    vec![secret("API_TOKEN", SECRET)],
    chrono::Duration::minutes(1),
  );
  let (server, api) = client_with_cache(&directory, &url, &runtime);
  let loaded = runtime_cache::load_runner(&server, &api, Some("payment-service/development"))
    .await
    .unwrap();
  task.abort();
  assert_eq!(loaded.source.as_str(), "cache");
  assert_eq!(requests.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_refused_token_is_not_sent_again() {
  let (url, requests, task) = scripted(vec![answer(
    "401 Unauthorized",
    &json!({"error": {"AUTHENTICATION_REQUIRED": "sign in"}}),
  )])
  .await;
  let directory = TempDir::new().unwrap();
  let (server, api) = client_without_cache(&directory, &url);
  let error = runtime_cache::load_runner(&server, &api, None)
    .await
    .unwrap_err()
    .to_string();
  task.abort();
  assert!(error.contains("AUTHENTICATION_REQUIRED"), "{error}");
  assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_names_the_project_file_its_environment_came_from() {
  use super::support::{Fixture, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let repo = fixture.checkout(json!({
    "server": fixture.url,
    "project": "fixture",
    "environment": "local",
  }));

  let mut command = fixture.command_in(&repo);
  command.args(["run", "--", "true"]);
  let result = output(command, None).await;
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(result.status.success(), "{stderr}");
  assert!(
    stderr.contains(&format!(
      "Dopbase: fixture/local ({id}) on {}, from {}, 0 key(s)",
      fixture.url,
      repo.join("dopbase.json").display()
    )),
    "{stderr}"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_names_the_project_file_when_its_environment_is_gone() {
  use super::support::{Fixture, failure, output};
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let repo = fixture.checkout(json!({
    "server": fixture.url,
    "project": "fixture",
    "environment": "deleted",
  }));

  let mut command = fixture.command_in(&repo);
  command.args(["run", "--", "true"]);
  let result = output(command, None).await;
  failure(
    &result,
    &format!(
      "Environment fixture/deleted from {} is unavailable.",
      repo.join("dopbase.json").display()
    ),
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_run_says_how_to_replace_a_saved_default_that_is_gone() {
  use super::support::{Fixture, failure};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "default", "fixture/local"]).await;
  fixture.json(&["env", "delete", &id, "--yes"]).await;

  let result = fixture.run(&["run", "--", "true"]).await;
  failure(
    &result,
    "Saved default environment fixture/local is unavailable. Set a new one with `dopbase env default",
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_runner_token_runs_its_own_environment_whatever_the_project_file_picks() {
  use super::support::{Fixture, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "create", "fixture/staging"]).await;
  let created = fixture
    .json(&["token", "create", &id, "--name", "runner"])
    .await;
  let repo = fixture.checkout(json!({
    "server": fixture.url,
    "project": "fixture",
    "environment": "local",
    "branches": {"staging": "staging"},
  }));
  fs::create_dir_all(repo.join(".git")).unwrap();
  fs::write(repo.join(".git/HEAD"), "ref: refs/heads/staging\n").unwrap();

  let mut command = fixture.command_in(&repo);
  command
    .env("DOPBASE_TOKEN", created["plaintextToken"].as_str().unwrap())
    .args(["run", "--", "sh", "-c", "printf child-ok"]);
  let result = output(command, None).await;
  assert!(
    result.status.success(),
    "{}",
    String::from_utf8_lossy(&result.stderr)
  );
  assert_eq!(result.stdout, b"child-ok");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_runner_token_names_dopbase_env_when_that_picked_the_environment() {
  use super::support::{Fixture, failure, output};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture.json(&["env", "create", "fixture/staging"]).await;
  let created = fixture
    .json(&["token", "create", &id, "--name", "runner"])
    .await;
  let repo = fixture.checkout(json!({"server": fixture.url, "project": "fixture"}));

  let mut command = fixture.command_in(&repo);
  command
    .env("DOPBASE_TOKEN", created["plaintextToken"].as_str().unwrap())
    .env("DOPBASE_ENV", "staging")
    .args(["run", "--", "true"]);
  let result = output(command, None).await;
  failure(&result, "The runner token cannot access fixture/staging.");
  // Only a saved setting gets its origin named; a variable you set is yours.
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(!stderr.contains("came from"), "{stderr}");
}
