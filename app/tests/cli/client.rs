use app::cli::{
  client::{
    ApiClient, Credential, CredentialSource, authenticated_client, is_authentication_error,
    is_conflict_error, normalize_login_email,
  },
  failure,
  local_config::{ClientConfig, ResolvedServer, ServerSource},
};
use reqwest::{Method, StatusCode};
use std::{
  collections::BTreeMap,
  process::{Command as ProcessCommand, Stdio},
};
use tempfile::TempDir;
use tokio::{
  io::{AsyncReadExt, AsyncWriteExt},
  net::TcpListener,
  time::{Duration, timeout},
};

#[test]
fn login_email_is_trimmed_lowercased_and_validated() {
  assert_eq!(
    normalize_login_email("  Admin@Dopbase.COM  ").unwrap(),
    "admin@dopbase.com"
  );
  assert_eq!(
    normalize_login_email("not-an-email")
      .unwrap_err()
      .to_string(),
    "Enter a valid email address."
  );
}

#[test]
fn run_client_requires_existing_authentication_without_prompting() {
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: "http://localhost:8840".into(),
    source: ServerSource::Default,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  let error = authenticated_client(
    &server,
    Credential {
      token: None,
      source: CredentialSource::None,
      email: None,
      ..Default::default()
    },
  )
  .err()
  .unwrap()
  .to_string();
  assert_eq!(
    error,
    "Dopbase authentication is required. Run `dopbase login` first or set DOPBASE_TOKEN."
  );
}

async fn api_response(
  method: Method,
  body: Option<serde_json::Value>,
  status: &str,
  response_body: &str,
  content_type: &str,
) -> (anyhow::Result<serde_json::Value>, String) {
  let (url, server_task) = one_response(status, response_body, content_type).await;
  let (_directory, client) = client_for(&url);
  let result = client
    .request(
      method,
      "/api/v1/environments/env_fixture/secrets/export",
      body,
    )
    .await;
  (result, server_task.await.unwrap())
}

/// A client signed in with `test-token`, for the server at `url`.
fn client_for(url: &str) -> (TempDir, ApiClient) {
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  let client = ApiClient::new(&server, Some("test-token".into())).unwrap();
  (directory, client)
}

/// A server that answers one request with `status` and `response_body`, and
/// hands back the raw request it received.
async fn one_response(
  status: &str,
  response_body: &str,
  content_type: &str,
) -> (String, tokio::task::JoinHandle<String>) {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let status = status.to_owned();
  let response_body = response_body.to_owned();
  let content_type = content_type.to_owned();
  let server_task = tokio::spawn(async move {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut request = Vec::new();
    let mut buffer = [0_u8; 2048];
    let header_end = loop {
      let count = stream.read(&mut buffer).await.unwrap();
      assert!(count > 0, "request ended before its headers");
      request.extend_from_slice(&buffer[..count]);
      if let Some(end) = request.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
        break end + 4;
      }
    };
    let headers = String::from_utf8_lossy(&request[..header_end]);
    let content_length = headers
      .lines()
      .find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name
          .eq_ignore_ascii_case("content-length")
          .then(|| value.trim().parse::<usize>().unwrap())
      })
      .unwrap_or(0);
    while request.len() < header_end + content_length {
      let count = stream.read(&mut buffer).await.unwrap();
      assert!(count > 0, "request ended before its body");
      request.extend_from_slice(&buffer[..count]);
    }
    stream
      .write_all(
        format!(
          "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
          response_body.len()
        )
        .as_bytes(),
      )
      .await
      .unwrap();
    String::from_utf8(request).unwrap()
  });
  (format!("http://{address}"), server_task)
}

async fn response_error(
  status: &str,
  body: &str,
) -> anyhow::Error {
  api_response(Method::GET, None, status, body, "application/json")
    .await
    .0
    .unwrap_err()
}

#[tokio::test]
async fn empty_export_post_has_an_explicit_zero_content_length() {
  let (result, request) = api_response(
    Method::POST,
    None,
    "200 OK",
    r#"{"data":{"entries":[{"key":"API_KEY","value":"fixture-value"}]}}"#,
    "application/json",
  )
  .await;
  assert!(request.starts_with("POST /api/v1/environments/env_fixture/secrets/export "));
  assert!(
    request
      .to_ascii_lowercase()
      .contains("\r\ncontent-length: 0\r\n")
  );
  assert!(request.ends_with("\r\n\r\n"));
  assert_eq!(result.unwrap()["entries"][0]["value"], "fixture-value");
}

#[tokio::test]
async fn json_requests_preserve_their_body_and_content_length() {
  for method in [Method::POST, Method::PUT, Method::PATCH] {
    let body = serde_json::json!({"password":"fixture-password","label":"日本語"});
    let expected_body = serde_json::to_string(&body).unwrap();
    let (result, request) = api_response(
      method,
      Some(body),
      "200 OK",
      r#"{"data":null}"#,
      "application/json",
    )
    .await;
    let (headers, sent_body) = request.split_once("\r\n\r\n").unwrap();
    let content_length = headers.lines().find_map(|line| {
      let (name, value) = line.split_once(':')?;
      name
        .eq_ignore_ascii_case("content-length")
        .then(|| value.trim())
    });
    assert_eq!(
      content_length,
      Some(expected_body.len().to_string().as_str())
    );
    assert_eq!(sent_body, expected_body);
    assert!(result.unwrap().is_null());
  }
}

#[tokio::test]
async fn requests_name_the_cli_version() {
  let (result, request) = api_response(
    Method::GET,
    None,
    "200 OK",
    r#"{"data":null}"#,
    "application/json",
  )
  .await;
  let expected = format!("\r\nuser-agent: dopbase/{}\r\n", env!("CARGO_PKG_VERSION"));
  assert!(
    request.to_ascii_lowercase().contains(&expected),
    "{request}"
  );
  assert!(result.unwrap().is_null());
}

#[tokio::test]
async fn bodyless_get_and_delete_requests_keep_their_existing_framing() {
  for method in [Method::GET, Method::DELETE] {
    let (result, request) = api_response(
      method,
      None,
      "200 OK",
      r#"{"data":null}"#,
      "application/json",
    )
    .await;
    assert!(!request.to_ascii_lowercase().contains("\r\ncontent-length:"));
    assert!(request.ends_with("\r\n\r\n"));
    assert!(result.unwrap().is_null());
  }
}

#[tokio::test]
async fn non_json_errors_preserve_status_without_exposing_response_bodies() {
  for (status, content_type, body) in [
    (
      "411 Length Required",
      "text/html",
      "<html>private-response-marker</html>",
    ),
    ("401 Unauthorized", "text/plain", "private-response-marker"),
    (
      "409 Conflict",
      "application/json",
      "private-response-marker",
    ),
    (
      "502 Bad Gateway",
      "text/html",
      "<html>private-response-marker</html>",
    ),
  ] {
    let (result, _) = api_response(Method::POST, None, status, body, content_type).await;
    let error = result.unwrap_err();
    assert_eq!(
      format!("{error:#}"),
      format!("server returned {status} (non-JSON response)")
    );
    assert_eq!(is_authentication_error(&error), status.starts_with("401"));
    assert_eq!(is_conflict_error(&error), status.starts_with("409"));
    assert!(!format!("{error:#}").contains("private-response-marker"));
  }
}

#[tokio::test]
async fn malformed_successful_responses_remain_errors() {
  let (result, _) = api_response(
    Method::GET,
    None,
    "200 OK",
    "<html>private-response-marker</html>",
    "text/html",
  )
  .await;
  let error = result.unwrap_err();
  let message = format!("{error:#}");
  assert!(message.contains("server returned an invalid JSON response"));
  assert!(!message.contains("private-response-marker"));
  assert!(!is_authentication_error(&error));
}

#[tokio::test]
async fn api_client_classifies_response_statuses() {
  let error = response_error(
    "401 Unauthorized",
    r#"{"error":{"AUTHENTICATION_INVALID":"The provided credential is invalid."}}"#,
  )
  .await;
  assert!(is_authentication_error(&error));
  assert!(error.to_string().contains("AUTHENTICATION_INVALID"));

  let error = response_error(
    "409 Conflict",
    r#"{"error":{"PROJECT_ALREADY_EXISTS":"A project with this name already exists."}}"#,
  )
  .await;
  assert!(is_conflict_error(&error));
  assert!(error.to_string().contains("PROJECT_ALREADY_EXISTS"));
}

#[tokio::test]
async fn json_errors_keep_the_codes_the_server_sent() {
  let body = r#"{"error":{"A_FIRST":"First problem.","B_SECOND":"Second problem."}}"#;
  let (url, server) = one_response("409 Conflict", body, "application/json").await;
  let (_directory, client) = client_for(&url);
  let download = client
    .download_bytes("/api/v1/backups/nightly.dop")
    .await
    .unwrap_err();
  server.await.unwrap();

  for (source, error) in [
    ("request", response_error("409 Conflict", body).await),
    ("download", download),
    ("upload", upload("409 Conflict", body).await.0.unwrap_err()),
  ] {
    assert_eq!(
      failure::errors(&error),
      BTreeMap::from([
        ("A_FIRST".to_owned(), "First problem.".to_owned()),
        ("B_SECOND".to_owned(), "Second problem.".to_owned()),
      ]),
      "{source}"
    );
  }
}

#[test]
fn plaintext_access_rejects_non_interactive_execution_before_connecting() {
  for (args, way_out) in [
    (
      vec!["secret", "get", "billing/production", "API_KEY", "--reveal"],
      "set DOPBASE_TOKEN to a personal token",
    ),
    (
      vec!["export", "demo/local", "--stdout"],
      "set DOPBASE_TOKEN to a runner or personal token",
    ),
  ] {
    let directory = TempDir::new().unwrap();
    let output = ProcessCommand::new(env!("CARGO_BIN_EXE_dopbase"))
      .args([
        "--server",
        "http://127.0.0.1:1",
        "--data-dir",
        directory.path().to_str().unwrap(),
      ])
      .args(args)
      .stdin(Stdio::null())
      .output()
      .unwrap();

    assert!(!output.status.success(), "{output:?}");
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
      stderr.contains("interactive password confirmation is required for plaintext secret access"),
      "{stderr}"
    );
    assert!(stderr.contains(way_out), "{stderr}");
  }
}

#[tokio::test]
async fn connection_failure_is_concise_and_actionable() {
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: "http://127.0.0.1:1".into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  let client = ApiClient::new(&server, None).unwrap();

  let error = client
    .request(Method::GET, "/api/v1/environments", None)
    .await
    .err()
    .unwrap();
  let message = format!("{error:#}");

  assert_eq!(
    message,
    "Could not connect to Dopbase at http://127.0.0.1:1.\n\
Check that the server is running and verify the active server with `dopbase status`."
  );
  assert!(!message.contains("GET /api/v1/environments"));
  assert!(!message.contains("Request:"));
  assert!(!message.contains("error sending request"));
  assert!(!message.contains("tcp connect error"));
  assert!(!message.contains("os error"));
}

#[tokio::test]
async fn api_client_does_not_follow_redirects() {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let server_task = tokio::spawn(async move {
    let (mut stream, _) = listener.accept().await.unwrap();
    let mut request = [0_u8; 2048];
    let _ = stream.read(&mut request).await.unwrap();
    stream
      .write_all(
        b"HTTP/1.1 302 Found\r\nLocation: /redirected\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
      )
      .await
      .unwrap();
    stream.shutdown().await.unwrap();
    timeout(Duration::from_millis(250), listener.accept())
      .await
      .is_err()
  });
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: format!("http://{address}"),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };

  let error = ApiClient::new(&server, Some("secret-token".into()))
    .unwrap()
    .request(Method::GET, "/start", None)
    .await
    .unwrap_err()
    .to_string();

  assert!(error.contains("server returned 302 Found"), "{error}");
  assert!(server_task.await.unwrap(), "client followed the redirect");
}

// Production review, must fix 6: encoding can't stop a `.` or `..` path
// value, since a URL parser reads it as a step up whether encoded or not.
// The client refuses such a path before it connects.
#[tokio::test]
async fn paths_the_url_parser_would_rewrite_are_refused_before_sending() {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: format!("http://{address}"),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  let client = ApiClient::new(&server, Some("secret-token".into())).unwrap();
  for reference in ["..", "."] {
    let path = app::constants::api::projects::item(reference);
    let error = client
      .request(Method::DELETE, &path, None)
      .await
      .unwrap_err()
      .to_string();
    assert!(
      error.contains("would change where it goes"),
      "{reference}: {error}"
    );
  }
  // The same for a path written by hand.
  let error = client
    .request(Method::GET, "/api/v1/projects/../users", None)
    .await
    .unwrap_err()
    .to_string();
  assert!(error.contains("would change where it goes"), "{error}");
  assert!(
    timeout(Duration::from_millis(250), listener.accept())
      .await
      .is_err(),
    "the client connected"
  );
}

async fn download_error(
  status: &str,
  body: &str,
  content_type: &str,
) -> String {
  let (url, server) = one_response(status, body, content_type).await;
  let (_directory, client) = client_for(&url);
  let error = client
    .download_bytes("/api/v1/backups/bkp_fixture/download")
    .await
    .unwrap_err();
  server.await.unwrap();
  format!("{error:#}")
}

#[tokio::test]
async fn a_failed_download_reports_each_error_the_server_names() {
  let message = download_error(
    "409 Conflict",
    r#"{"error":{"A_FIRST":"First problem.","B_SECOND":7}}"#,
    "application/json",
  )
  .await;
  assert_eq!(
    message,
    "A_FIRST: First problem.\nB_SECOND: Download failed."
  );
}

#[tokio::test]
async fn a_failed_download_without_named_errors_reports_the_status() {
  for (body, content_type) in [
    ("<html>private-response-marker</html>", "text/html"),
    (r#"{"error":"private-response-marker"}"#, "application/json"),
  ] {
    assert_eq!(
      download_error("502 Bad Gateway", body, content_type).await,
      "server returned 502 Bad Gateway"
    );
  }
}

async fn upload(
  status: &str,
  body: &str,
) -> (anyhow::Result<serde_json::Value>, String) {
  let (url, server) = one_response(status, body, "application/json").await;
  let (_directory, client) = client_for(&url);
  let result = client
    .upload_multipart(
      "/api/v1/environments/env_fixture/import",
      "secrets.env",
      b"FIXTURE_KEY=fixture-value\n".to_vec(),
    )
    .await;
  (result, server.await.unwrap())
}

#[tokio::test]
async fn an_upload_sends_the_file_alone_and_returns_the_data() {
  let (result, request) = upload("200 OK", r#"{"data":{"imported":1}}"#).await;
  assert_eq!(result.unwrap(), serde_json::json!({"imported": 1}));
  assert!(
    request.contains(r#"name="file"; filename="secrets.env""#),
    "{request}"
  );
  assert!(request.contains("FIXTURE_KEY=fixture-value\n"), "{request}");
  assert!(!request.contains("master_key"), "{request}");
  assert!(!request.contains("setup_token"), "{request}");
}

#[tokio::test]
async fn a_failed_upload_reports_each_error_the_server_names() {
  let (result, _) = upload(
    "400 Bad Request",
    r#"{"error":{"A_FIRST":"First problem.","B_SECOND":null}}"#,
  )
  .await;
  assert_eq!(
    format!("{:#}", result.unwrap_err()),
    "A_FIRST: First problem.\nB_SECOND: Upload failed."
  );
}

#[tokio::test]
async fn a_failed_upload_without_named_errors_reports_the_status() {
  let (result, _) = upload("413 Payload Too Large", r#"{"message":"too big"}"#).await;
  assert_eq!(
    format!("{:#}", result.unwrap_err()),
    "server returned 413 Payload Too Large"
  );
}

/// A server that hands out one device code and answers the n-th poll with
/// the n-th of `statuses`, repeating the last. Returns its URL and the times
/// the polls arrived.
async fn device_login_server(
  device: serde_json::Value,
  statuses: Vec<serde_json::Value>,
) -> (
  String,
  std::sync::Arc<std::sync::Mutex<Vec<std::time::Instant>>>,
) {
  use axum::{Json, Router, routing::post};
  use serde_json::json;
  let polls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
  let seen = std::sync::Arc::clone(&polls);
  let router = Router::new()
    .route(
      app::constants::api::auth::CLI_DEVICE,
      post(move || {
        let device = device.clone();
        async move { Json(json!({ "data": device })) }
      }),
    )
    .route(
      app::constants::api::auth::CLI_TOKEN,
      post(move || {
        let mut polls = seen.lock().unwrap();
        polls.push(std::time::Instant::now());
        let status = statuses[(polls.len() - 1).min(statuses.len() - 1)].clone();
        async move { Json(json!({ "data": status })) }
      }),
    );
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let url = format!("http://{}", listener.local_addr().unwrap());
  tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
  (url, polls)
}

/// A device code that may be polled right away for `expires_in` seconds.
fn device_code(expires_in: u64) -> serde_json::Value {
  serde_json::json!({
    "deviceCode": "device-fixture",
    "userCode": "ABCD-EFGH",
    "verificationUriComplete": "http://127.0.0.1/cli?code=ABCD-EFGH",
    "interval": 0,
    "expiresIn": expires_in,
  })
}

fn pending() -> serde_json::Value {
  serde_json::json!({"status": "pending"})
}

fn approved() -> serde_json::Value {
  serde_json::json!({
    "status": "approved",
    "session": {"token": "dbc_browser-session", "email": "admin@dopbase.com"},
  })
}

async fn browser_login(
  url: &str,
  save: bool,
) -> (TempDir, ResolvedServer, anyhow::Result<ApiClient>) {
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  let result = timeout(
    Duration::from_secs(15),
    app::cli::client::browser_login(
      &server,
      false,
      save.then_some(app::cli::client::SaveTo::Login),
    ),
  )
  .await
  .expect("browser login kept waiting");
  (directory, server, result)
}

#[tokio::test]
async fn browser_login_waits_through_pending_and_can_skip_saving() {
  let (url, polls) = device_login_server(device_code(60), vec![pending(), approved()]).await;
  let (_directory, server, result) = browser_login(&url, false).await;
  result.unwrap();
  assert_eq!(polls.lock().unwrap().len(), 2);
  assert!(app::cli::session::load(&server).unwrap().is_none());
}

#[tokio::test]
async fn browser_login_backs_off_when_the_server_asks_it_to_slow_down() {
  let (url, polls) = device_login_server(
    device_code(60),
    vec![serde_json::json!({"status": "slowDown"}), approved()],
  )
  .await;
  let (_directory, _server, result) = browser_login(&url, false).await;
  result.unwrap();
  let polls = polls.lock().unwrap();
  assert_eq!(polls.len(), 2);
  assert!(
    polls[1] - polls[0] >= Duration::from_secs(5),
    "{:?}",
    polls[1] - polls[0]
  );
}

#[tokio::test]
async fn browser_login_stops_on_a_status_it_does_not_know() {
  let (url, _) = device_login_server(
    device_code(1),
    vec![serde_json::json!({"status": "denied"})],
  )
  .await;
  let (_directory, _server, result) = browser_login(&url, true).await;
  let message = format!("{:#}", result.err().unwrap());
  assert!(message.contains("unknown login status"), "{message}");
}

#[tokio::test]
async fn browser_login_gives_up_once_the_request_expires() {
  let (url, _) = device_login_server(device_code(0), vec![pending()]).await;
  let (_directory, server, result) = browser_login(&url, true).await;
  let message = format!("{:#}", result.err().unwrap());
  assert!(
    message.contains("expired before it was approved"),
    "{message}"
  );
  assert!(app::cli::session::load(&server).unwrap().is_none());
}

use app::cli::client::{credential_from_sources, environment_token_set, validate_runner_token};
#[test]
fn environment_token_has_priority_over_the_saved_credential() {
  let environment = "dbs_BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
  let credential = credential_from_sources(
    Ok(environment.into()),
    Some("/work/project".into()),
    |_| panic!("a folder token must not be loaded when DOPBASE_TOKEN is set"),
    || panic!("saved credentials must not be loaded when DOPBASE_TOKEN is set"),
  )
  .unwrap();

  assert_eq!(credential.token.as_deref(), Some(environment));
  assert!(matches!(credential.source, CredentialSource::Environment));
}

#[test]
fn runner_token_validation_rejects_empty_wrong_prefix_and_wrong_length() {
  assert!(validate_runner_token("dbs_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA").is_ok());
  for token in [
    "",
    "dbc_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    "dbs_too-short",
    "dbs_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA!",
  ] {
    assert!(validate_runner_token(token).is_err(), "accepted {token:?}");
  }
}

#[test]
fn invalid_environment_token_never_loads_saved_credentials() {
  for environment in [
    Ok(String::new()),
    Err(std::env::VarError::NotUnicode("invalid".into())),
  ] {
    assert!(
      credential_from_sources(
        environment,
        Some("/work/project".into()),
        |_| panic!("invalid environment credentials must not fall back to a folder token"),
        || panic!("invalid environment credentials must not fall back to saved credentials"),
      )
      .is_err()
    );
  }
}

#[test]
fn environment_token_set_follows_the_credential_rules() {
  assert!(!environment_token_set(Err(std::env::VarError::NotPresent)).unwrap());
  assert!(environment_token_set(Ok("dpp_anything".into())).unwrap());
  let empty = environment_token_set(Ok(String::new()))
    .unwrap_err()
    .to_string();
  assert!(empty.contains("set but empty"), "{empty}");
  let invalid = environment_token_set(Err(std::env::VarError::NotUnicode("x".into())))
    .unwrap_err()
    .to_string();
  assert!(invalid.contains("invalid Unicode"), "{invalid}");
}

/// A server that answers every request `delay` after reading its headers.
async fn slow_server(delay: Duration) -> ResolvedServer {
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  tokio::spawn(async move {
    while let Ok((mut stream, _)) = listener.accept().await {
      tokio::spawn(async move {
        let mut request = Vec::new();
        let mut buffer = [0_u8; 2048];
        while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
          let count = stream.read(&mut buffer).await.unwrap();
          if count == 0 {
            return;
          }
          request.extend_from_slice(&buffer[..count]);
        }
        tokio::time::sleep(delay).await;
        let _ = stream
          .write_all(
            b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 12\r\nConnection: close\r\n\r\nbackup-bytes",
          )
          .await;
      });
    }
  });
  let directory = TempDir::new().unwrap();
  ResolvedServer {
    url: format!("http://{address}"),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  }
}

#[tokio::test]
async fn a_backup_download_gets_the_transfer_limit() {
  let server = slow_server(Duration::from_millis(1500)).await;
  let client = ApiClient::new(&server, Some("test-token".into()))
    .unwrap()
    .with_timeouts(Duration::from_secs(1), Duration::from_secs(10));

  let bytes = client
    .download_bytes("/api/v1/backups/nightly.dop")
    .await
    .unwrap();

  assert_eq!(bytes, b"backup-bytes");
}

#[tokio::test]
async fn an_ordinary_request_past_its_limit_says_which_limit() {
  let server = slow_server(Duration::from_millis(1500)).await;
  let client = ApiClient::new(&server, Some("test-token".into()))
    .unwrap()
    .with_timeouts(Duration::from_secs(1), Duration::from_secs(10));

  let error = client
    .request(Method::GET, "/api/v1/environments", None)
    .await
    .unwrap_err();

  assert_eq!(
    format!("{error:#}"),
    format!(
      "Dopbase at {} did not respond within 1 second.\n\
Check the network connection and that the server is running, then try again.",
      server.url
    )
  );
}

#[tokio::test]
async fn a_connect_timeout_is_reported_as_a_failed_connection() {
  // Nothing answers on this address, so connecting runs into its limit.
  // On a network that refuses it at once instead, the answer is the same.
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: "http://10.255.255.1:9".into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  let client = ApiClient::new(&server, Some("test-token".into()))
    .unwrap()
    .with_connect_timeout(Duration::from_secs(1))
    .unwrap();

  let error = client
    .request(Method::GET, "/api/v1/environments", None)
    .await
    .unwrap_err();

  assert_eq!(
    format!("{error:#}"),
    "Could not connect to Dopbase at http://10.255.255.1:9.\n\
Check that the server is running and verify the active server with `dopbase status`."
  );
}

/// A server that answers `refused` to `dpp_folder` on `refused_method` and
/// 200 to anything else, and keeps the token of every request in order.
async fn folder_token_server(
  refused: u16,
  refused_method: Method,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
  use axum::{Json, Router, http::HeaderMap, response::IntoResponse};
  use serde_json::json;
  let tokens = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
  let seen = std::sync::Arc::clone(&tokens);
  let router = Router::new().fallback(move |method: Method, headers: HeaderMap| {
    let token = headers
      .get("authorization")
      .and_then(|value| value.to_str().ok())
      .and_then(|value| value.strip_prefix("Bearer "))
      .unwrap_or_default()
      .to_owned();
    seen.lock().unwrap().push(token.clone());
    let refuse = token == "dpp_folder" && method == refused_method;
    async move {
      if refuse {
        (
          axum::http::StatusCode::from_u16(refused).unwrap(),
          Json(json!({"error": {"REFUSED": "Refused."}})),
        )
          .into_response()
      } else {
        Json(json!({"data": {"ok": true}})).into_response()
      }
    }
  });
  let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let url = format!("http://{}", listener.local_addr().unwrap());
  tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
  (url, tokens)
}

/// A client using the folder token, with `fallback` as your login.
fn folder_client(
  url: &str,
  fallback: Option<&str>,
) -> ApiClient {
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  ApiClient::for_credential(
    &server,
    Credential {
      token: Some("dpp_folder".into()),
      source: CredentialSource::FolderToken,
      folder: Some("/work/repo".into()),
      fallback: fallback.map(str::to_owned),
      ..Default::default()
    },
  )
  .unwrap()
}

#[tokio::test]
async fn a_refused_folder_token_switches_to_your_login_for_good() {
  let (url, tokens) = folder_token_server(401, Method::GET).await;
  let api = folder_client(&url, Some("dbc_login"));

  api
    .request(Method::GET, "/api/v1/projects", None)
    .await
    .unwrap();
  api
    .request(Method::GET, "/api/v1/projects", None)
    .await
    .unwrap();
  assert_eq!(
    *tokens.lock().unwrap(),
    ["dpp_folder", "dbc_login", "dbc_login"]
  );
}

#[tokio::test]
async fn a_change_the_folder_token_cannot_make_uses_your_login() {
  let (url, tokens) = folder_token_server(403, Method::POST).await;
  let api = folder_client(&url, Some("dbc_login"));

  api
    .request(
      Method::POST,
      "/api/v1/projects",
      Some(serde_json::json!({})),
    )
    .await
    .unwrap();
  assert_eq!(*tokens.lock().unwrap(), ["dpp_folder", "dbc_login"]);
}

#[tokio::test]
async fn a_read_the_folder_token_cannot_make_is_not_retried() {
  let (url, tokens) = folder_token_server(403, Method::GET).await;
  let api = folder_client(&url, Some("dbc_login"));

  let error = api
    .request(Method::GET, "/api/v1/projects", None)
    .await
    .unwrap_err();
  assert!(error.to_string().contains("REFUSED"), "{error}");
  assert_eq!(*tokens.lock().unwrap(), ["dpp_folder"]);
}

#[tokio::test]
async fn a_refused_folder_token_without_a_login_is_reported() {
  let (url, tokens) = folder_token_server(401, Method::GET).await;
  let api = folder_client(&url, None);

  assert!(
    api
      .request(Method::GET, "/api/v1/projects", None)
      .await
      .is_err()
  );
  assert_eq!(*tokens.lock().unwrap(), ["dpp_folder"]);
}

#[test]
fn a_refused_project_token_says_whether_it_is_unknown_or_not_allowed() {
  use app::cli::client::refused_credential;
  let unknown = refused_credential(CredentialSource::FolderToken, StatusCode::UNAUTHORIZED);
  let not_allowed = refused_credential(CredentialSource::FolderToken, StatusCode::FORBIDDEN);
  assert!(
    unknown.starts_with("this project's saved token is invalid, expired or revoked"),
    "{unknown}"
  );
  assert!(
    not_allowed.starts_with("this project's saved token can't run this command"),
    "{not_allowed}"
  );
}

#[test]
fn a_refused_saved_login_says_whether_it_expired_or_is_not_allowed() {
  use app::cli::client::refused_credential;
  let expired = refused_credential(CredentialSource::EncryptedSession, StatusCode::UNAUTHORIZED);
  let not_allowed = refused_credential(CredentialSource::EncryptedSession, StatusCode::FORBIDDEN);
  assert!(
    expired.starts_with("your saved login has expired. Run `dopbase login`"),
    "{expired}"
  );
  assert!(
    not_allowed.starts_with("your saved login can't run this command"),
    "{not_allowed}"
  );
}

fn stored(token: &str) -> app::cli::session::StoredSession {
  app::cli::session::StoredSession {
    token: token.into(),
    email: None,
  }
}

#[test]
fn a_folder_token_comes_before_your_login_and_keeps_it_as_the_fallback() {
  let credential = credential_from_sources(
    Err(std::env::VarError::NotPresent),
    Some("/work/repo".into()),
    |_| Ok(Some(stored("dpp_folder"))),
    || Ok(Some(stored("dbc_login"))),
  )
  .unwrap();

  assert!(matches!(credential.source, CredentialSource::FolderToken));
  assert_eq!(credential.token.as_deref(), Some("dpp_folder"));
  assert_eq!(credential.fallback.as_deref(), Some("dbc_login"));
  assert_eq!(credential.folder, Some("/work/repo".into()));
}

#[test]
fn without_a_folder_token_your_login_is_used() {
  let credential = credential_from_sources(
    Err(std::env::VarError::NotPresent),
    Some("/work/repo".into()),
    |_| Ok(None),
    || Ok(Some(stored("dbc_login"))),
  )
  .unwrap();

  assert!(matches!(
    credential.source,
    CredentialSource::EncryptedSession
  ));
  assert_eq!(credential.token.as_deref(), Some("dbc_login"));
  assert_eq!(credential.fallback, None);
}
