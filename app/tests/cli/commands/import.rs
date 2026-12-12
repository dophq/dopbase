use app::cli::{
  local_config::{ClientConfig, ResolvedServer, ServerSource},
  session,
};
use axum::{Json, Router, extract::State, routing::get};
use serde_json::{Value, json};
use std::{
  process::Command,
  sync::{Arc, Mutex},
};
use tempfile::TempDir;

const TOKEN: &str = "dbc_secret-format-test";
const SECRET_MARKER: &str = "secret-value-marker";

#[derive(Clone, Default)]
struct CapturedRequests {
  import: Arc<Mutex<Option<Value>>>,
}

async fn session_handler() -> Json<Value> {
  Json(json!({"data":{"email":"admin@dopbase.com"}}))
}

async fn resolve_handler() -> Json<Value> {
  Json(json!({"data":{"id":"env_01TEST"}}))
}

async fn import_handler(
  State(requests): State<CapturedRequests>,
  Json(body): Json<Value>,
) -> Json<Value> {
  *requests.import.lock().unwrap() = Some(body);
  Json(json!({
    "data": {
      "addedKeys": ["API_KEY", "DATABASE_URL"],
      "updatedKeys": [],
      "unchangedKeys": [],
      "deletedKeys": [],
      "dryRun": true,
      "revision": "revision-1"
    }
  }))
}

async fn start_server() -> (CapturedRequests, String, tokio::task::JoinHandle<()>) {
  let requests = CapturedRequests::default();
  let router = Router::new()
    .route("/api/v1/auth/session", get(session_handler))
    .route("/api/v1/environments/resolve", get(resolve_handler))
    .route(
      "/api/v1/environments/{id}/secrets/import",
      axum::routing::post(import_handler),
    )
    .with_state(requests.clone());
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  let task = tokio::spawn(async move {
    axum::serve(listener, router).await.unwrap();
  });
  (requests, format!("http://{address}"), task)
}

fn save_session(
  directory: &TempDir,
  url: &str,
) {
  let server = ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  };
  session::save(&server, TOKEN, Some("admin@dopbase.com")).unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn import_infers_toml_from_the_filename_and_preserves_dry_run() {
  let (requests, url, server) = start_server().await;
  let directory = TempDir::new().unwrap();
  save_session(&directory, &url);
  let source = directory.path().join("secrets.toml");
  std::fs::write(
    &source,
    format!("DATABASE_URL = \"{SECRET_MARKER}\"\nAPI_KEY = \"token\"\n"),
  )
  .unwrap();
  let output = Command::new(env!("CARGO_BIN_EXE_dopbase"))
    .args([
      "--server",
      &url,
      "--data-dir",
      directory.path().to_str().unwrap(),
      "--json",
      "import",
      "storefront/development",
      source.to_str().unwrap(),
      "--dry-run",
    ])
    .output()
    .unwrap();
  server.abort();

  assert!(output.status.success(), "{output:?}");
  let body = requests.import.lock().unwrap().clone().unwrap();
  assert_eq!(body["mode"], "merge");
  assert_eq!(body["dryRun"], true);
  assert_eq!(body["entries"][0], json!({"key":"API_KEY","value":"token"}));
  assert_eq!(
    body["entries"][1],
    json!({"key":"DATABASE_URL","value":SECRET_MARKER})
  );
  assert!(!String::from_utf8_lossy(&output.stdout).contains(SECRET_MARKER));
  assert!(!String::from_utf8_lossy(&output.stderr).contains(SECRET_MARKER));
}

#[tokio::test(flavor = "multi_thread")]
async fn import_merge_and_replace_preserve_state_until_confirmed() {
  use super::support::{Fixture, failure};
  use reqwest::Method;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture
    .request(
      Method::PUT,
      &format!("/api/v1/environments/{id}/secrets/KEEP"),
      Some(json!({"value":"original"})),
    )
    .await;
  let source = fixture.directory.path().join("import.json");
  std::fs::write(&source, r#"{"NEW":"merge-private-marker"}"#).unwrap();
  let merged = fixture
    .json(&["import", &id, source.to_str().unwrap()])
    .await;
  assert_eq!(merged["addedKeys"], json!(["NEW"]));
  assert_eq!(
    fixture
      .json(&["secret", "list", &id])
      .await
      .as_array()
      .unwrap()
      .len(),
    2
  );
  std::fs::write(&source, r#"{"NEW":"replacement-private-marker"}"#).unwrap();
  failure(
    &fixture
      .run(&["import", &id, source.to_str().unwrap(), "--replace"])
      .await,
    "Pass --yes",
  );
  let data = fixture
    .request(
      Method::POST,
      &format!("/api/v1/environments/{id}/secrets/NEW/reveal"),
      None,
    )
    .await;
  assert_eq!(data["value"], "merge-private-marker");
  assert_eq!(
    fixture
      .json(&["secret", "list", &id])
      .await
      .as_array()
      .unwrap()
      .len(),
    2
  );
  let replaced = fixture
    .json(&[
      "import",
      &id,
      source.to_str().unwrap(),
      "--replace",
      "--yes",
    ])
    .await;
  assert_eq!(replaced["deletedKeys"], json!(["KEEP"]));
  assert_eq!(replaced["updatedKeys"], json!(["NEW"]));
  let data = fixture
    .request(
      Method::POST,
      &format!("/api/v1/environments/{id}/secrets/NEW/reveal"),
      None,
    )
    .await;
  assert_eq!(data["value"], "replacement-private-marker");
  assert_eq!(
    fixture
      .json(&["secret", "list", &id])
      .await
      .as_array()
      .unwrap()
      .len(),
    1
  );
}

/// The fixture environment with `KEEP` set to `original` and `CERT` stored
/// as a file secret. Returns its id.
async fn environment_with_a_file_secret(fixture: &super::support::Fixture) -> String {
  let id = fixture.environment().await;
  fixture
    .request(
      reqwest::Method::PUT,
      &format!("/api/v1/environments/{id}/secrets/KEEP"),
      Some(json!({"value":"original"})),
    )
    .await;
  let pem = fixture.directory.path().join("server.pem");
  std::fs::write(&pem, "-----BEGIN CERTIFICATE-----\nMIIB\n").unwrap();
  let saved = fixture
    .run(&[
      "secret",
      "set",
      &id,
      "CERT",
      "--file",
      pem.to_str().unwrap(),
    ])
    .await;
  assert!(saved.status.success());
  id
}

#[tokio::test(flavor = "multi_thread")]
async fn import_dry_run_counts_each_kind_of_change_and_names_file_secrets_it_would_touch() {
  use super::support::{Fixture, field};
  let fixture = Fixture::new().await;
  let id = environment_with_a_file_secret(&fixture).await;
  let source = fixture.directory.path().join("import.json");
  std::fs::write(
    &source,
    r#"{"KEEP":"original","CERT":"plain-now","NEW":"added","OTHER":"added"}"#,
  )
  .unwrap();
  let preview = fixture
    .run(&["import", &id, source.to_str().unwrap(), "--dry-run"])
    .await;
  assert!(preview.status.success());
  for (label, count) in [
    ("Added:", "2"),
    ("Updated:", "1"),
    ("Unchanged:", "1"),
    ("Deleted:", "0"),
  ] {
    assert_eq!(field(&preview.stdout, label), count, "{label}");
  }
  let warning = String::from_utf8_lossy(&preview.stderr);
  assert!(warning.contains("would change or delete"), "{warning}");
  assert!(warning.contains("CERT"), "{warning}");
  assert_eq!(
    fixture
      .json(&["secret", "list", &id])
      .await
      .as_array()
      .unwrap()
      .len(),
    2
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn import_replace_marks_a_file_secret_among_the_keys_it_deletes() {
  use super::support::{Fixture, field};
  let fixture = Fixture::new().await;
  let id = environment_with_a_file_secret(&fixture).await;
  let source = fixture.directory.path().join("import.json");
  std::fs::write(&source, r#"{"KEEP":"original"}"#).unwrap();
  let replaced = fixture
    .run(&[
      "import",
      &id,
      source.to_str().unwrap(),
      "--replace",
      "--yes",
    ])
    .await;
  assert!(replaced.status.success());
  let warning = String::from_utf8_lossy(&replaced.stderr);
  assert!(warning.contains("CERT (file)"), "{warning}");
  assert!(warning.contains("changed or deleted"), "{warning}");
  assert_eq!(field(&replaced.stdout, "Deleted:"), "1");
  assert_eq!(
    fixture.json(&["secret", "list", &id]).await[0]["key"],
    "KEEP"
  );
}
