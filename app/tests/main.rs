use app::{config::ServerConfig, server};
use axum::{
  Router,
  body::{Body, to_bytes},
  http::{Request, header},
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::Barrier;
use tower::ServiceExt;

async fn test_app() -> (TempDir, app::state::AppState, Router) {
  let (directory, state, router) = test_app_with_docs(true).await;
  (directory, state, router)
}

async fn test_app_with_docs(docs_enabled: bool) -> (TempDir, app::state::AppState, Router) {
  test_app_with_ui(docs_enabled, true).await
}

async fn test_app_with_ui(
  docs_enabled: bool,
  web_ui_enabled: bool,
) -> (TempDir, app::state::AppState, Router) {
  let directory = TempDir::new().unwrap();
  let database = directory.path().join("dopbase.db");
  let config = ServerConfig {
    data_dir: directory.path().to_path_buf(),
    database_url: format!("sqlite://{}", database.display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: directory.path().join("master.key"),
    },
    docs_enabled,
    web_ui_enabled,
    features: app::services::features::Features::all(),
    // Re-authentication is off by default; these tests check the prompt.
    reauth_interval_minutes: 10,
    ..ServerConfig::default()
  };
  let state = server::build_setup_state(config).await.unwrap();
  let router = server::router(state.clone());
  (directory, state, router)
}

/// A router over the same data and sessions, with `features` in place of
/// the instance's, as after a restart with other settings.
fn with_features(
  state: &app::state::AppState,
  features: app::services::features::Features,
) -> Router {
  let mut config = (*state.config).clone();
  config.features = features;
  let mut state = state.clone();
  state.config = std::sync::Arc::new(config);
  server::router(state)
}

/// Asserts a request was refused because `setting` is off.
fn feature_disabled(
  status: u16,
  body: &Value,
  setting: &str,
) {
  assert_eq!(status, 403, "{body}");
  let message = body["error"]["FEATURE_DISABLED"].as_str();
  assert!(
    message.is_some_and(|message| message.contains(setting)),
    "{body}"
  );
}

async fn call(
  router: &Router,
  method: &str,
  path: &str,
  token: Option<&str>,
  body: Option<Value>,
) -> (u16, Value, axum::http::HeaderMap) {
  let mut builder = Request::builder().method(method).uri(path);
  if let Some(token) = token {
    builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
  }
  if body.is_some() {
    builder = builder.header(header::CONTENT_TYPE, "application/json");
  }
  let request = builder
    .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
    .unwrap();
  let response = router.clone().oneshot(request).await.unwrap();
  let status = response.status().as_u16();
  let headers = response.headers().clone();
  let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
  let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
  (status, json, headers)
}

async fn get(
  router: &Router,
  path: &str,
) -> axum::response::Response {
  let request = Request::builder().uri(path).body(Body::empty()).unwrap();
  router.clone().oneshot(request).await.unwrap()
}

/// Takes every pooled database connection but one, as a busy server would.
/// A request that holds one connection and asks for a second then waits out
/// the pool's timeout. Drop the result to give them back.
async fn hold_all_but_one_connection(
  state: &app::state::AppState
) -> Vec<sqlx::pool::PoolConnection<sqlx::Sqlite>> {
  let pool = state.db.pool();
  let mut held = Vec::new();
  for _ in 1..pool.options().get_max_connections() {
    held.push(pool.acquire().await.unwrap());
  }
  held
}

/// After the pool closed its idle connections, a deleted database fails
/// the next connection before any pool hook runs.
#[cfg(unix)]
#[tokio::test]
async fn a_request_that_fails_on_a_deleted_database_reports_it_gone() {
  let (directory, state, router) = test_app().await;
  let pool = state.db.pool();
  while pool.num_idle() > 0 {
    pool.acquire().await.unwrap().detach();
  }
  std::fs::remove_file(directory.path().join("dopbase.db")).unwrap();

  let response = get(&router, app::constants::api::bootstrap::STATUS).await;
  assert_eq!(response.status(), 500);
  assert!(state.db.is_gone());
}

async fn admin_environment() -> (TempDir, app::state::AppState, Router, String, String) {
  let (directory, state, router) = test_app().await;
  let setup = state.setup.read().await.token.clone().unwrap();
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/bootstrap/admin",
    None,
    Some(json!({"setupToken":setup,"email":"admin@dopbase.com","password":"correct-horse-123"})),
  )
  .await;
  assert_eq!(status, 201);
  let (_, login, _) = call(
    &router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(json!({"email":"admin@dopbase.com","password":"correct-horse-123","sessionKind":"cli"})),
  )
  .await;
  let token = login["data"]["token"].as_str().unwrap().to_owned();
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(&token),
    Some(json!({"name":"concurrency-test"})),
  )
  .await;
  assert_eq!(status, 201);
  let (status, environment, _) = call(
    &router,
    "POST",
    "/api/v1/projects/concurrency-test/environments",
    Some(&token),
    Some(json!({"name":"production"})),
  )
  .await;
  assert_eq!(status, 201);
  let environment_id = environment["data"]["id"].as_str().unwrap().to_owned();
  (directory, state, router, token, environment_id)
}

async fn bootstrap_admin(
  state: &app::state::AppState,
  router: &Router,
) -> String {
  let setup = state.setup.read().await.token.clone().unwrap();
  let (status, _, _) = call(
    router,
    "POST",
    "/api/v1/bootstrap/admin",
    None,
    Some(json!({"setupToken":setup,"email":"admin@dopbase.com","password":"correct-horse-123"})),
  )
  .await;
  assert_eq!(status, 201);
  let (status, login, _) = call(
    router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(json!({"email":"admin@dopbase.com","password":"correct-horse-123","sessionKind":"cli"})),
  )
  .await;
  assert_eq!(status, 200);
  login["data"]["token"].as_str().unwrap().to_owned()
}

fn assert_environment_id(id: &str) {
  assert_eq!(id.len(), 10, "unexpected environment ID: {id}");
  assert!(id.starts_with("env_"), "unexpected environment ID: {id}");
  assert!(
    id[4..].bytes().all(|byte| byte.is_ascii_digit()),
    "unexpected environment ID: {id}"
  );
  assert_ne!(id, "env_000000");
}

#[tokio::test]
async fn environment_references_accept_project_names_and_ids() {
  let (_directory, state, router) = test_app().await;
  let token = bootstrap_admin(&state, &router).await;
  let (status, project, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(&token),
    Some(json!({"name":"payment-service"})),
  )
  .await;
  assert_eq!(status, 201);
  let project_id = project["data"]["id"].as_str().unwrap();

  let (status, environment, _) = call(
    &router,
    "POST",
    "/api/v1/projects/payment-service/environments",
    Some(&token),
    Some(json!({"name":"production"})),
  )
  .await;
  assert_eq!(status, 201);
  let environment_id = environment["data"]["id"].as_str().unwrap();

  for reference in [
    environment_id.to_owned(),
    "payment-service/production".into(),
    format!("{project_id}/production"),
  ] {
    let encoded: String = url::form_urlencoded::byte_serialize(reference.as_bytes()).collect();
    let (status, resolved, _) = call(
      &router,
      "GET",
      &format!("/api/v1/environments/resolve?reference={encoded}"),
      Some(&token),
      None,
    )
    .await;
    assert_eq!(status, 200, "failed to resolve {reference}: {resolved}");
    assert_eq!(resolved["data"]["id"], environment_id);
  }
  state.db.close().await;
}

#[tokio::test]
async fn project_and_environment_conflicts_leave_existing_data_unchanged() {
  let (_directory, state, router) = test_app().await;
  let token = bootstrap_admin(&state, &router).await;
  let (status, initialized, _) = call(
    &router,
    "POST",
    "/api/v1/projects/init",
    Some(&token),
    Some(json!({
      "projectName":"conflict-test",
      "environmentName":"production",
      "entries":[{"key":"API_KEY","value":"original"}]
    })),
  )
  .await;
  assert_eq!(status, 201);
  let project_id = initialized["data"]["project"]["id"].as_str().unwrap();

  let (status, conflict, _) = call(
    &router,
    "POST",
    "/api/v1/projects/init",
    Some(&token),
    Some(json!({
      "projectName":"conflict-test",
      "environmentName":"staging",
      "entries":[{"key":"SHOULD_NOT_EXIST","value":"private"}]
    })),
  )
  .await;
  assert_eq!(status, 409);
  assert_eq!(
    conflict["error"]["PROJECT_ALREADY_EXISTS"],
    "A project with this name already exists."
  );

  let (status, conflict, _) = call(
    &router,
    "POST",
    "/api/v1/projects/conflict-test/environments",
    Some(&token),
    Some(json!({"name":"production"})),
  )
  .await;
  assert_eq!(status, 409);
  assert_eq!(
    conflict["error"]["ENVIRONMENT_ALREADY_EXISTS"],
    "An environment with this name already exists in the project."
  );

  let environment_count: i64 =
    sqlx::query_scalar("SELECT COUNT(*) FROM environments WHERE project_id=?")
      .bind(project_id)
      .fetch_one(state.db.pool())
      .await
      .unwrap();
  let secret_count: i64 = sqlx::query_scalar(
    "SELECT COUNT(*) FROM secrets WHERE environment_id IN (SELECT id FROM environments WHERE project_id=?)",
  )
  .bind(project_id)
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  assert_eq!(environment_count, 1);
  assert_eq!(secret_count, 1);
  state.db.close().await;
}

#[tokio::test]
async fn environment_id_creation_retries_insert_collisions() {
  let (_directory, state, router) = test_app().await;
  let token = bootstrap_admin(&state, &router).await;
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(&token),
    Some(json!({"name":"collisions"})),
  )
  .await;
  assert_eq!(status, 201);

  sqlx::query("CREATE TABLE environment_insert_attempts(count INTEGER NOT NULL)")
    .execute(state.db.pool())
    .await
    .unwrap();
  sqlx::query("INSERT INTO environment_insert_attempts(count) VALUES(0)")
    .execute(state.db.pool())
    .await
    .unwrap();
  sqlx::query(
    "CREATE TRIGGER ignore_first_four_environment_inserts BEFORE INSERT ON environments WHEN (SELECT count FROM environment_insert_attempts)<4 BEGIN UPDATE environment_insert_attempts SET count=count+1; SELECT RAISE(IGNORE); END",
  )
  .execute(state.db.pool())
  .await
  .unwrap();
  let (status, environment, _) = call(
    &router,
    "POST",
    "/api/v1/projects/collisions/environments",
    Some(&token),
    Some(json!({"name":"production"})),
  )
  .await;
  assert_eq!(status, 201);
  assert_environment_id(environment["data"]["id"].as_str().unwrap());
  let ignored_attempts: i64 = sqlx::query_scalar("SELECT count FROM environment_insert_attempts")
    .fetch_one(state.db.pool())
    .await
    .unwrap();
  assert_eq!(ignored_attempts, 4);
  state.db.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_environment_creation_allocates_unique_random_ids() {
  let (_directory, state, router) = test_app().await;
  let token = bootstrap_admin(&state, &router).await;
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(&token),
    Some(json!({"name":"parallel"})),
  )
  .await;
  assert_eq!(status, 201);

  let barrier = std::sync::Arc::new(Barrier::new(10));
  let mut tasks = Vec::new();
  for number in 0..10 {
    let router = router.clone();
    let token = token.clone();
    let barrier = barrier.clone();
    tasks.push(tokio::spawn(async move {
      barrier.wait().await;
      call(
        &router,
        "POST",
        "/api/v1/projects/parallel/environments",
        Some(&token),
        Some(json!({"name":format!("environment-{number}")})),
      )
      .await
    }));
  }

  let mut ids = Vec::new();
  for task in tasks {
    let (status, body, _) = task.await.unwrap();
    assert_eq!(status, 201, "environment create body: {body:?}");
    ids.push(body["data"]["id"].as_str().unwrap().to_owned());
  }
  for id in &ids {
    assert_environment_id(id);
  }
  ids.sort();
  ids.dedup();
  assert_eq!(ids.len(), 10);
  state.db.close().await;
}

#[tokio::test]
async fn repeated_environment_id_collisions_return_internal_error_and_roll_back_init() {
  let (_directory, state, router) = test_app().await;
  let token = bootstrap_admin(&state, &router).await;
  sqlx::query(
    "CREATE TRIGGER reject_environment_inserts BEFORE INSERT ON environments BEGIN SELECT RAISE(IGNORE); END",
  )
    .execute(state.db.pool())
    .await
    .unwrap();

  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/projects/init",
    Some(&token),
    Some(json!({
      "projectName":"rolled-back",
      "environmentName":"production",
      "entries":[]
    })),
  )
  .await;
  assert_eq!(status, 500);
  assert!(body["error"]["INTERNAL_ERROR"].is_string());
  let project_count: i64 =
    sqlx::query_scalar("SELECT COUNT(*) FROM projects WHERE name='rolled-back'")
      .fetch_one(state.db.pool())
      .await
      .unwrap();
  assert_eq!(project_count, 0);
  state.db.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn concurrent_secret_sets_increment_every_version() {
  let (_directory, state, router, token, environment_id) = admin_environment().await;
  let path = format!("/api/v1/environments/{environment_id}/secrets/SHARED");
  let barrier = std::sync::Arc::new(Barrier::new(20));
  let mut tasks = Vec::new();
  for value in 0..20 {
    let router = router.clone();
    let token = token.clone();
    let path = path.clone();
    let barrier = barrier.clone();
    tasks.push(tokio::spawn(async move {
      barrier.wait().await;
      call(
        &router,
        "PUT",
        &path,
        Some(&token),
        Some(json!({"value":format!("value-{value}")})),
      )
      .await
      .0
    }));
  }
  for task in tasks {
    assert_eq!(task.await.unwrap(), 200);
  }
  let (_, listed, _) = call(
    &router,
    "GET",
    &format!("/api/v1/environments/{environment_id}/secrets"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(listed["data"][0]["version"], 20);
  let audit_count: i64 = sqlx::query_scalar(
    "SELECT COUNT(*) FROM audit_events WHERE action IN ('secret.created','secret.updated')",
  )
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  assert_eq!(audit_count, 20);
  let stored: Vec<i64> =
    sqlx::query_scalar("SELECT version FROM secret_versions WHERE key='SHARED' ORDER BY version")
      .fetch_all(state.db.pool())
      .await
      .unwrap();
  assert_eq!(stored, (1..=20).collect::<Vec<_>>());
  state.db.close().await;
}

#[tokio::test]
async fn import_rejects_stale_revisions_during_preview_and_apply() {
  let (_directory, state, router, token, environment_id) = admin_environment().await;
  let base = format!("/api/v1/environments/{environment_id}/secrets");
  let (_, preview, _) = call(
    &router,
    "POST",
    &format!("{base}/import"),
    Some(&token),
    Some(json!({"mode":"replace","dryRun":true,"entries":[{"key":"A","value":"one"}]})),
  )
  .await;
  let revision = preview["data"]["revision"].as_str().unwrap();
  let (status, snapshot, _) = call(
    &router,
    "POST",
    &format!("{base}/export"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(snapshot["data"]["revision"], revision);
  assert!(snapshot["data"]["entries"].as_array().unwrap().is_empty());
  assert!(snapshot["data"]["envLayout"].is_null());
  let (status, _, _) = call(
    &router,
    "PUT",
    &format!("{base}/B"),
    Some(&token),
    Some(json!({"value":"concurrent"})),
  )
  .await;
  assert_eq!(status, 200);
  let (status, body, _) = call(
    &router,
    "POST",
    &format!("{base}/import"),
    Some(&token),
    Some(json!({"mode":"replace","dryRun":false,"expectedRevision":revision,"entries":[{"key":"A","value":"one"}]})),
  )
  .await;
  assert_eq!(status, 409);
  assert!(body["error"]["IMPORT_PREVIEW_STALE"].is_string());
  let (status, body, _) = call(
    &router,
    "POST",
    &format!("{base}/import"),
    Some(&token),
    Some(json!({"mode":"replace","dryRun":true,"expectedRevision":revision,"entries":[]})),
  )
  .await;
  assert_eq!(status, 409);
  assert!(body["error"]["IMPORT_PREVIEW_STALE"].is_string());
  state.db.close().await;
}

#[tokio::test]
async fn failed_audit_insert_rolls_back_project_rename() {
  let (_directory, state, router, token, _environment_id) = admin_environment().await;
  sqlx::query(
    "CREATE TRIGGER reject_audit BEFORE INSERT ON audit_events BEGIN SELECT RAISE(FAIL, 'audit disabled'); END",
  )
  .execute(state.db.pool())
  .await
  .unwrap();
  let (status, _, _) = call(
    &router,
    "PATCH",
    "/api/v1/projects/concurrency-test",
    Some(&token),
    Some(json!({"name":"should-not-stick"})),
  )
  .await;
  assert_eq!(status, 500);
  let name: String = sqlx::query_scalar("SELECT name FROM projects WHERE name='concurrency-test'")
    .fetch_one(state.db.pool())
    .await
    .unwrap();
  assert_eq!(name, "concurrency-test");
  state.db.close().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_token_revokes_create_one_transition_and_one_audit() {
  let (_directory, state, router, token, environment_id) = admin_environment().await;
  let (_, created, _) = call(
    &router,
    "POST",
    &format!("/api/v1/environments/{environment_id}/tokens"),
    Some(&token),
    Some(json!({"name":"deploy","role":"runner"})),
  )
  .await;
  let token_id = created["data"]["token"]["id"].as_str().unwrap().to_owned();
  let path = format!("/api/v1/tokens/{token_id}/revoke");
  let barrier = std::sync::Arc::new(Barrier::new(2));
  let mut tasks = Vec::new();
  for _ in 0..2 {
    let router = router.clone();
    let admin_token = token.clone();
    let path = path.clone();
    let barrier = barrier.clone();
    tasks.push(tokio::spawn(async move {
      barrier.wait().await;
      call(&router, "POST", &path, Some(&admin_token), None)
        .await
        .0
    }));
  }
  let mut statuses = Vec::new();
  for task in tasks {
    statuses.push(task.await.unwrap());
  }
  statuses.sort_unstable();
  assert_eq!(statuses, [200, 409]);
  let audit_count: i64 =
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE action='token.revoked'")
      .fetch_one(state.db.pool())
      .await
      .unwrap();
  assert_eq!(audit_count, 1);
  state.db.close().await;
}

#[tokio::test]
async fn audit_verification_chains_real_requests_and_reports_tampering() {
  let (_directory, state, router, token, environment_id) = admin_environment().await;
  // Real writes, so the chain covers more than the bootstrap records.
  for key in ["DATABASE_URL", "API_KEY"] {
    let (status, _, _) = call(
      &router,
      "PUT",
      &format!("/api/v1/environments/{environment_id}/secrets/{key}"),
      Some(&token),
      Some(json!({"value":format!("value-for-{key}")})),
    )
    .await;
    assert_eq!(status, 200);
  }

  let (status, report, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events/verify",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(report["data"]["ok"], json!(true));
  assert_eq!(report["data"]["unsequenced"], json!(0));
  assert_eq!(report["data"]["broken"], Value::Null);
  let records = report["data"]["records"].as_u64().unwrap();
  assert!(
    records >= 5,
    "expected bootstrap, login, project, environment and secret records, got {records}"
  );
  assert_eq!(report["data"]["headSeq"].as_u64(), Some(records));

  // Reviewing the chain is administrator-only, like the audit log itself.
  let (status, _, _) = call(&router, "GET", "/api/v1/audit-events/verify", None, None).await;
  assert_eq!(status, 401);
  let (_, created, _) = call(
    &router,
    "POST",
    &format!("/api/v1/environments/{environment_id}/tokens"),
    Some(&token),
    Some(json!({"name":"deploy","role":"runner"})),
  )
  .await;
  let runner_token = created["data"]["plaintextToken"].as_str().unwrap();
  let (status, _, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events/verify",
    Some(runner_token),
    None,
  )
  .await;
  assert_eq!(status, 403);

  // An anchor saved from this report matches until history changes.
  let head_seq = report["data"]["headSeq"].as_i64().unwrap();
  let head_hash = report["data"]["headHash"].as_str().unwrap().to_owned();
  let anchored = format!("/api/v1/audit-events/verify?anchorSeq={head_seq}&anchorHash={head_hash}");
  let (status, anchored_report, _) = call(&router, "GET", &anchored, Some(&token), None).await;
  assert_eq!(status, 200);
  assert_eq!(anchored_report["data"]["anchor"]["status"], "matched");
  assert_eq!(anchored_report["data"]["ok"], json!(true));
  let (status, _, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events/verify?anchorSeq=1",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(
    status, 400,
    "an anchor needs both its sequence and its hash"
  );

  // Editing a record in place breaks the chain at exactly that record. The
  // guard trigger only stops application bugs, so an attacker drops it.
  sqlx::query("DROP TRIGGER audit_events_sealed_immutable")
    .execute(state.db.pool())
    .await
    .unwrap();
  sqlx::query("UPDATE audit_events SET action='tampered.for.test' WHERE seq=2")
    .execute(state.db.pool())
    .await
    .unwrap();
  let (status, report, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events/verify",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(report["data"]["ok"], json!(false));
  assert_eq!(report["data"]["records"], json!(1));
  assert_eq!(report["data"]["broken"]["seq"], json!(2));
  assert!(
    report["data"]["broken"]["reason"]
      .as_str()
      .unwrap()
      .contains("hash"),
    "unexpected reason: {}",
    report["data"]["broken"]["reason"]
  );
  state.db.close().await;
}

#[tokio::test]
async fn health_and_openapi_are_available() {
  let (_directory, state, router) = test_app().await;
  let (status, body, _) = call(&router, "GET", "/api/v1/health", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(body["data"]["product"], "dopbase");
  let (status, spec, _) = call(&router, "GET", "/api/v1/openapi.json", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(spec["info"]["title"], "Dopbase API");
  assert_eq!(
    spec["info"]["description"],
    "API for managing Dopbase projects, environments, secrets, access, backups, and instance settings."
  );
  for path in [
    "/api/v1/health",
    "/api/v1/bootstrap/status",
    "/api/v1/bootstrap/admin",
    "/api/v1/auth/login",
    "/api/v1/auth/logout",
    "/api/v1/auth/session",
    "/api/v1/auth/reauthenticate",
    "/api/v1/auth/change-password",
    "/api/v1/projects",
    "/api/v1/projects/init",
    "/api/v1/projects/{project_ref}",
    "/api/v1/environments",
    "/api/v1/environments/resolve",
    "/api/v1/projects/{project_ref}/environments",
    "/api/v1/environments/{environment_id}",
    "/api/v1/environments/{environment_id}/secrets",
    "/api/v1/environments/{environment_id}/secrets/{key}",
    "/api/v1/environments/{environment_id}/secrets/{key}/reveal",
    "/api/v1/environments/{environment_id}/secrets/{key}/versions",
    "/api/v1/environments/{environment_id}/secrets/{key}/versions/{version}/reveal",
    "/api/v1/environments/{environment_id}/secrets/{key}/rollback",
    "/api/v1/environments/{environment_id}/secrets/import",
    "/api/v1/environments/{environment_id}/secrets/layout",
    "/api/v1/environments/{environment_id}/secrets/export",
    "/api/v1/environments/{environment_id}/secrets/runtime",
    "/api/v1/runtime/secrets",
    "/api/v1/environments/{environment_id}/tokens",
    "/api/v1/tokens/{token_id}/revoke",
    "/api/v1/audit-events",
    "/api/v1/backups",
    "/api/v1/backups/master-key",
    "/api/v1/backups/upload",
    "/api/v1/backups/{key}",
    "/api/v1/backups/{key}/restore",
    "/api/v1/instance",
    "/api/v1/status",
    "/api/v1/status/checks/run",
    "/api/v1/instance/factory-reset",
    "/api/v1/users",
    "/api/v1/users/identities",
    "/api/v1/users/{id}",
    "/api/v1/users/{id}/tokens",
    "/api/v1/users/{id}/tokens/{token_id}/revoke",
    "/api/v1/users/{id}/access",
    "/api/v1/grants",
    "/api/v1/groups",
  ] {
    assert!(
      spec["paths"][path].is_object(),
      "missing OpenAPI path {path}"
    );
  }
  for schema in [
    "ErrorBody",
    "UserResponse",
    "UserIdentity",
    "CreateUserRequest",
    "UpdateUserRequest",
    "AdminRole",
    "InstanceStatus",
    "StatusResponse",
    "Check",
    "HealthReport",
    "Activity",
    "FactoryResetPreview",
    "FactoryResetRequest",
    "PersonalTokenResponse",
    "CreatePersonalTokenRequest",
    "CreatedPersonalTokenResponse",
  ] {
    assert!(
      spec["components"]["schemas"][schema].is_object(),
      "missing OpenAPI schema {schema}"
    );
  }

  assert_eq!(
    spec["paths"]["/api/v1/users"]["get"]["summary"],
    "List users"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users/{id}"]["get"]["summary"],
    "Show a user"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users"]["post"]["summary"],
    "Create a user"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users/{id}"]["patch"]["summary"],
    "Update a user"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users/{id}"]["delete"]["summary"],
    "Delete a user"
  );
  assert_eq!(
    spec["paths"]["/api/v1/status"]["get"]["summary"],
    "Show instance status and health checks"
  );
  assert_eq!(
    spec["paths"]["/api/v1/instance/factory-reset"]["get"]["summary"],
    "Preview factory reset"
  );
  assert_eq!(
    spec["paths"]["/api/v1/instance/factory-reset"]["post"]["summary"],
    "Perform a factory reset"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users/{id}/tokens"]["get"]["summary"],
    "List personal tokens"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users/{id}/tokens"]["post"]["summary"],
    "Create a personal token"
  );
  assert_eq!(
    spec["paths"]["/api/v1/users/{id}/tokens/{token_id}/revoke"]["post"]["summary"],
    "Revoke a personal token"
  );
  state.db.close().await;
}

#[tokio::test]
async fn docs_routes_are_disabled_by_default() {
  let (_directory, state, router) = test_app_with_docs(false).await;
  let (status, body, _) = call(&router, "GET", "/api/v1/health", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(body["data"]["product"], "dopbase");
  let (status, body, _) = call(&router, "GET", "/api/v1/openapi.json", None, None).await;
  assert_eq!(status, 404);
  assert_eq!(
    body,
    json!({"success":false,"error":{"REQUEST_INVALID":"The requested API route was not found."}})
  );
  let (status, _, _) = call(&router, "GET", "/api/docs", None, None).await;
  assert_eq!(status, 404);
  state.db.close().await;
}

#[tokio::test]
async fn docs_can_be_enabled_per_config() {
  let (_directory, state, router) = test_app_with_docs(true).await;
  let request = Request::builder()
    .uri("/api/docs/")
    .body(Body::empty())
    .unwrap();
  let response = router.clone().oneshot(request).await.unwrap();
  assert_eq!(response.status().as_u16(), 200, "trailing-slash docs route");
  assert_eq!(
    response.headers().get(header::CONTENT_TYPE).unwrap(),
    "text/html"
  );
  let (status, spec, _) = call(&router, "GET", "/api/v1/openapi.json", None, None).await;
  assert_eq!(status, 200);
  assert!(spec["paths"]["/api/v1/health"].is_object());
  state.db.close().await;
}

#[tokio::test]
async fn embedded_admin_assets_keep_spa_and_cache_behavior() {
  let (_directory, state, router) = test_app().await;

  let root = get(&router, "/").await;
  assert_eq!(root.status(), 200);
  assert_eq!(root.headers()[header::CONTENT_TYPE], "text/html");
  assert_eq!(root.headers()[header::CACHE_CONTROL], "no-cache");

  let spa_route = get(&router, "/projects/example/settings").await;
  assert_eq!(spa_route.status(), 200);
  assert_eq!(spa_route.headers()[header::CONTENT_TYPE], "text/html");
  assert_eq!(spa_route.headers()[header::CACHE_CONTROL], "no-cache");

  // The icon keeps its name when it changes. A script has a hash of its
  // content in its name, so it never does.
  let icon = get(&router, "/favicon.svg").await;
  assert_eq!(icon.status(), 200);
  assert_eq!(icon.headers()[header::CONTENT_TYPE], "image/svg+xml");
  assert_eq!(
    icon.headers()[header::CACHE_CONTROL],
    "public, max-age=3600"
  );
  let script = get(&router, &main_script(&router).await).await;
  assert_eq!(script.status(), 200);
  assert_eq!(
    script.headers()[header::CACHE_CONTROL],
    "public, max-age=31536000, immutable"
  );

  // A tab from before an update asks for scripts that are gone. index.html
  // in their place would fail as a script.
  for path in [
    "/missing.js",
    "/old/Billing.page-1.js",
    "/assets/Billing.page-1.js",
    "/assets/missing",
  ] {
    assert_eq!(get(&router, path).await.status(), 404, "{path}");
  }
  state.db.close().await;
}

/// The path of the script that index.html loads.
async fn main_script(router: &Router) -> String {
  let page = to_bytes(get(router, "/").await.into_body(), usize::MAX)
    .await
    .unwrap();
  let page = std::str::from_utf8(&page).unwrap();
  let start = page.find("/assets/").unwrap();
  let end = start + page[start..].find(".js").unwrap();
  format!("{}.js", &page[start..end])
}

/// The answer to a client that sends `accepts` as its `accept-encoding`.
async fn get_accepting(
  router: &Router,
  path: &str,
  accepts: &str,
) -> axum::response::Response {
  let request = Request::builder()
    .uri(path)
    .header(header::ACCEPT_ENCODING, accepts)
    .body(Body::empty())
    .unwrap();
  router.clone().oneshot(request).await.unwrap()
}

/// The `content-encoding` of an answer to a client that takes `accepts`.
async fn encoding(
  router: &Router,
  path: &str,
  accepts: &str,
) -> Option<String> {
  let response = get_accepting(router, path, accepts).await;
  let encoding = response.headers().get(header::CONTENT_ENCODING)?;
  Some(encoding.to_str().unwrap().to_owned())
}

#[tokio::test]
async fn admin_text_files_are_compressed_for_browsers_that_take_gzip() {
  let (_directory, state, router) = test_app().await;
  let script = main_script(&router).await;
  for path in ["/", script.as_str(), "/favicon.svg"] {
    let plain = get(&router, path).await;
    assert_eq!(plain.headers().get(header::CONTENT_ENCODING), None);
    assert_eq!(plain.headers()[header::VARY], "accept-encoding", "{path}");
    let headers = plain.headers().clone();
    let plain = to_bytes(plain.into_body(), usize::MAX).await.unwrap();

    // The second answer comes from the copy that the first one made.
    for _ in 0..2 {
      let gzip = get_accepting(&router, path, "gzip, br").await;
      assert_eq!(gzip.headers()[header::CONTENT_ENCODING], "gzip", "{path}");
      for name in [header::VARY, header::CONTENT_TYPE, header::CACHE_CONTROL] {
        assert_eq!(gzip.headers()[&name], headers[&name], "{path} {name}");
      }
      let length = gzip.headers()[header::CONTENT_LENGTH].clone();
      let body = to_bytes(gzip.into_body(), usize::MAX).await.unwrap();
      assert_eq!(length, body.len().to_string().as_str(), "{path}");
      assert!(body.len() < plain.len(), "{path}");
      let mut unpacked = Vec::new();
      std::io::Read::read_to_end(
        &mut flate2::read::GzDecoder::new(body.as_ref()),
        &mut unpacked,
      )
      .unwrap();
      assert!(unpacked == plain, "{path} changed in the gzip copy");
    }
  }
  state.db.close().await;
}

#[tokio::test]
async fn admin_files_are_compressed_only_when_accept_encoding_allows_gzip() {
  let (_directory, state, router) = test_app().await;
  for (accepts, expected) in [
    ("GZIP", Some("gzip")),
    ("br, x-gzip;q=0.5", Some("gzip")),
    ("*", Some("gzip")),
    ("*;q=0, gzip", Some("gzip")),
    ("identity", None),
    ("gzip;q=0", None),
    ("gzip; q=0.000, br", None),
    ("*, gzip;q=0", None),
    ("*;q=0", None),
    ("gzip;q=high", None),
  ] {
    assert_eq!(
      encoding(&router, "/", accepts).await.as_deref(),
      expected,
      "{accepts}"
    );
  }
  state.db.close().await;
}

/// The unknown route is answered by the handler that serves the files.
#[tokio::test]
async fn api_answers_and_photos_are_never_compressed() {
  let (_directory, state, router) = test_app().await;
  for path in ["/api/v1/health", "/api/v1/no-such-route", "/og-image.jpg"] {
    let response = get_accepting(&router, path, "gzip, br").await;
    assert_eq!(
      response.headers().get(header::CONTENT_ENCODING),
      None,
      "{path}"
    );
    assert_eq!(response.headers().get(header::VARY), None, "{path}");
  }
  state.db.close().await;
}

#[tokio::test]
async fn validation_uses_required_error_map() {
  let (_directory, state, router) = test_app().await;
  let setup = state.setup.read().await.token.clone().unwrap();
  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/bootstrap/admin",
    None,
    Some(json!({"setupToken":setup,"email":"invalid","password":"123456789012"})),
  )
  .await;
  assert_eq!(status, 422);
  assert_eq!(
    body,
    json!({"success":false,"error":{"EMAIL_INVALID":"Please use proper email"}})
  );
  state.db.close().await;
}

#[tokio::test]
async fn malformed_json_uses_required_error_map() {
  let (_directory, state, router) = test_app().await;
  let request = Request::builder()
    .method("POST")
    .uri("/api/v1/auth/login")
    .header(header::CONTENT_TYPE, "application/json")
    .body(Body::from("{"))
    .unwrap();
  let response = router.oneshot(request).await.unwrap();
  assert_eq!(response.status(), 400);
  let body: Value =
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
  assert_eq!(
    body,
    json!({"success":false,"error":{"REQUEST_INVALID":"The request could not be processed."}})
  );
  state.db.close().await;
}

#[tokio::test]
async fn unknown_api_route_uses_required_error_map() {
  let (_directory, state, router) = test_app().await;
  let (status, body, _) = call(&router, "GET", "/api/v1/unknown", None, None).await;
  assert_eq!(status, 404);
  assert_eq!(
    body,
    json!({"success":false,"error":{"REQUEST_INVALID":"The requested API route was not found."}})
  );
  state.db.close().await;
}

#[tokio::test]
async fn end_to_end_admin_and_runner_flow() {
  let (_directory, state, router) = test_app().await;
  let setup = state.setup.read().await.token.clone().unwrap();
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/bootstrap/admin",
    None,
    Some(json!({"setupToken":setup,"email":"admin@dopbase.com","password":"correct-horse-123"})),
  )
  .await;
  assert_eq!(status, 201);
  let (status, login, _) = call(
    &router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(json!({"email":"admin@dopbase.com","password":"correct-horse-123","sessionKind":"cli"})),
  )
  .await;
  assert_eq!(status, 200);
  let admin_token = login["data"]["token"].as_str().unwrap();
  let (status, project, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(admin_token),
    Some(json!({"name":"payment-service"})),
  )
  .await;
  assert_eq!(status, 201);
  assert_eq!(project["data"]["name"], "payment-service");
  let (status, environment, _) = call(
    &router,
    "POST",
    "/api/v1/projects/payment-service/environments",
    Some(admin_token),
    Some(json!({"name":"production"})),
  )
  .await;
  assert_eq!(status, 201);
  let environment_id = environment["data"]["id"].as_str().unwrap();
  let secret_path = format!("/api/v1/environments/{environment_id}/secrets/DATABASE_URL");
  let (status, _, _) = call(
    &router,
    "PUT",
    &secret_path,
    Some(admin_token),
    Some(json!({"value":"postgres://private"})),
  )
  .await;
  assert_eq!(status, 200);
  let (status, reveal, _) = call(
    &router,
    "POST",
    &format!("{secret_path}/reveal"),
    Some(admin_token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(reveal["data"]["value"], "postgres://private");
  let (status, created, _) = call(
    &router,
    "POST",
    &format!("/api/v1/environments/{environment_id}/tokens"),
    Some(admin_token),
    Some(json!({"name":"production-server","role":"runner"})),
  )
  .await;
  assert_eq!(status, 201);
  let runner = created["data"]["plaintextToken"].as_str().unwrap();
  let (status, runtime, _) = call(
    &router,
    "GET",
    &format!("/api/v1/environments/{environment_id}/secrets/runtime"),
    Some(runner),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(runtime["data"]["entries"][0]["value"], "postgres://private");
  let (status, denied, _) = call(&router, "GET", "/api/v1/projects", Some(runner), None).await;
  assert_eq!(status, 403);
  assert!(denied["error"]["AUTHORIZATION_DENIED"].is_string());
  let (status, audit, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events?limit=10",
    Some(admin_token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert!(!audit["data"]["items"].as_array().unwrap().is_empty());
  state.db.close().await;
}

#[tokio::test]
async fn env_layout_persists_with_import_and_omits_values() {
  let (_directory, state, router) = test_app().await;
  let setup = state.setup.read().await.token.clone().unwrap();
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/bootstrap/admin",
    None,
    Some(json!({"setupToken":setup,"email":"admin@dopbase.com","password":"correct-horse-123"})),
  )
  .await;
  assert_eq!(status, 201);
  let (status, login, _) = call(
    &router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(json!({"email":"admin@dopbase.com","password":"correct-horse-123","sessionKind":"cli"})),
  )
  .await;
  assert_eq!(status, 200);
  let token = login["data"]["token"].as_str().unwrap();
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(token),
    Some(json!({"name":"layout-service"})),
  )
  .await;
  assert_eq!(status, 201);
  let (status, environment, _) = call(
    &router,
    "POST",
    "/api/v1/projects/layout-service/environments",
    Some(token),
    Some(json!({"name":"production"})),
  )
  .await;
  assert_eq!(status, 201);
  let environment_id = environment["data"]["id"].as_str().unwrap();
  let base = format!("/api/v1/environments/{environment_id}/secrets");

  // No layout is stored until the editor saves one.
  let (status, body, _) = call(&router, "GET", &format!("{base}/layout"), Some(token), None).await;
  assert_eq!(status, 200);
  assert!(body["data"]["layout"].is_null());

  // A dry-run import carrying a layout must not persist it.
  let layout_text = "# connection\nDATABASE_URL=\n\n# app\nAPI_KEY=\n";
  let (status, dry, _) = call(
    &router,
    "POST",
    &format!("{base}/import"),
    Some(token),
    Some(json!({
        "mode":"replace",
        "dryRun":true,
        "entries":[
            {"key":"DATABASE_URL","value":"postgres://private"},
            {"key":"API_KEY","value":"k-123"}
        ],
        "envLayout":layout_text
    })),
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(dry["data"]["addedKeys"].as_array().unwrap().len(), 2);
  let revision = dry["data"]["revision"].clone();
  let (status, body, _) = call(&router, "GET", &format!("{base}/layout"), Some(token), None).await;
  assert_eq!(status, 200);
  assert!(body["data"]["layout"].is_null());

  // Applying the import persists the layout exactly as submitted — and
  // never with secret values inside.
  let (status, _, _) = call(
    &router,
    "POST",
    &format!("{base}/import"),
    Some(token),
    Some(json!({
        "mode":"replace",
        "dryRun":false,
        "entries":[
            {"key":"DATABASE_URL","value":"postgres://private"},
            {"key":"API_KEY","value":"k-123"}
        ],
        "envLayout":layout_text,
        "expectedRevision":revision
    })),
  )
  .await;
  assert_eq!(status, 200);
  let (status, body, _) = call(&router, "GET", &format!("{base}/layout"), Some(token), None).await;
  assert_eq!(status, 200);
  assert_eq!(body["data"]["layout"], layout_text);
  assert!(
    !body["data"]["layout"]
      .as_str()
      .unwrap()
      .contains("postgres")
  );

  let (_, snapshot, _) = call(
    &router,
    "POST",
    &format!("{base}/export"),
    Some(token),
    None,
  )
  .await;
  assert_eq!(snapshot["data"]["envLayout"], layout_text);
  assert_eq!(snapshot["data"]["entries"].as_array().unwrap().len(), 2);
  for layout in [
    "API_KEY=plaintext-private-marker",
    "API_KEY=\nAPI_KEY=",
    "not a slot",
  ] {
    for dry_run in [true, false] {
      let (status, body, _) = call(&router, "POST", &format!("{base}/import"), Some(token),
        Some(json!({"mode":"replace","dryRun":dry_run,"entries":[],"envLayout":layout,"expectedRevision":snapshot["data"]["revision"]}))).await;
      assert_eq!(status, 422);
      assert!(body["error"]["ENV_LAYOUT_INVALID"].is_string());
      assert!(!body.to_string().contains("plaintext-private-marker"));
    }
  }

  // A layout beyond the size limit is rejected.
  let huge = "x".repeat(64 * 1024 + 1);
  let (status, _, _) = call(
    &router,
    "POST",
    &format!("{base}/import"),
    Some(token),
    Some(json!({
        "mode":"replace",
        "dryRun":false,
        "entries":[{"key":"DATABASE_URL","value":"v"}],
        "envLayout":huge
    })),
  )
  .await;
  assert_eq!(status, 422);
  state.db.close().await;
}

#[tokio::test]
async fn password_reverification_is_rate_limited() {
  let (_directory, state, router, token, _environment_id) = admin_environment().await;
  // Five wrong attempts exhaust the account budget shared by reauthenticate,
  // change-password, and factory-reset. The sixth is throttled.
  for _ in 0..5 {
    let (status, _, _) = call(
      &router,
      "POST",
      "/api/v1/auth/reauthenticate",
      Some(&token),
      Some(json!({"password":"wrong-password"})),
    )
    .await;
    assert_eq!(status, 401);
  }
  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/auth/reauthenticate",
    Some(&token),
    Some(json!({"password":"wrong-password"})),
  )
  .await;
  assert_eq!(status, 429);
  assert!(body["error"].get("RATE_LIMITED").is_some());
  // Even the correct password is refused while locked out.
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/auth/reauthenticate",
    Some(&token),
    Some(json!({"password":"correct-horse-123"})),
  )
  .await;
  assert_eq!(status, 429);
  state.db.close().await;
}

// Security audit v1 H2: wrong logins sent in parallel each used to pass the
// limiter's check before any failure was recorded. Only answers of 401 run
// a password check, so at most five may come back as 401.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn parallel_wrong_logins_check_at_most_five_passwords() {
  let (_directory, state, router) = test_app().await;
  bootstrap_admin(&state, &router).await;
  let barrier = std::sync::Arc::new(Barrier::new(20));
  let mut tasks = Vec::new();
  for _ in 0..20 {
    let router = router.clone();
    let barrier = barrier.clone();
    tasks.push(tokio::spawn(async move {
      barrier.wait().await;
      call(
        &router,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(
          json!({"email":"admin@dopbase.com","password":"wrong-password-1","sessionKind":"cli"}),
        ),
      )
      .await
      .0
    }));
  }
  let mut checked = 0;
  for task in tasks {
    match task.await.unwrap() {
      401 => checked += 1,
      429 => {}
      other => panic!("unexpected status {other}"),
    }
  }
  assert!(checked <= 5, "{checked} password checks ran");
  state.db.close().await;
}

#[tokio::test]
async fn wrong_logins_count_down_the_same_way_for_unknown_emails() {
  let (_directory, state, router) = test_app().await;
  bootstrap_admin(&state, &router).await;
  let login = |email: &'static str, password: &'static str| {
    let router = router.clone();
    async move {
      let (status, body, _) = call(
        &router,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"email":email,"password":password,"sessionKind":"cli"})),
      )
      .await;
      (status, body)
    }
  };
  let expected = [
    "Email or password is wrong.",
    "Email or password is wrong. 3 more tries, then a 5-minute pause.",
    "Email or password is wrong. 2 more tries, then a 5-minute pause.",
    "Email or password is wrong. 1 more try, then a 5-minute pause.",
    "Email or password is wrong.",
  ];
  for message in expected {
    let (status, known) = login("admin@dopbase.com", "wrong-password").await;
    assert_eq!(status, 401);
    assert_eq!(known["error"]["AUTHENTICATION_INVALID"], message);
    // An unknown email reads the same, so replies do not reveal accounts.
    let (status, unknown) = login("ghost@dopbase.com", "wrong-password").await;
    assert_eq!(status, 401);
    assert_eq!(unknown, known);
  }
  for (email, password) in [
    ("admin@dopbase.com", "wrong-password"),
    ("admin@dopbase.com", "correct-horse-123"),
    ("ghost@dopbase.com", "wrong-password"),
  ] {
    let (status, body) = login(email, password).await;
    assert_eq!(status, 429, "{email}");
    assert_eq!(
      body["error"]["RATE_LIMITED"], "Too many tries. Wait 5 minutes, then try again.",
      "{email}"
    );
  }
  state.db.close().await;
}

/// A password sign-in from `address`, the way a real connection arrives.
async fn login_from(
  router: &Router,
  address: &str,
  email: &str,
  password: &str,
) -> (u16, Value, axum::http::HeaderMap) {
  let mut request = Request::builder()
    .method("POST")
    .uri("/api/v1/auth/login")
    .header(header::CONTENT_TYPE, "application/json")
    .body(Body::from(
      json!({"email":email,"password":password,"sessionKind":"cli"}).to_string(),
    ))
    .unwrap();
  request.extensions_mut().insert(axum::extract::ConnectInfo(
    address.parse::<std::net::SocketAddr>().unwrap(),
  ));
  let response = router.clone().oneshot(request).await.unwrap();
  let status = response.status().as_u16();
  let headers = response.headers().clone();
  let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
  (status, serde_json::from_slice(&bytes).unwrap(), headers)
}

// Pentest 2026-11 vuln-0001: five wrong passwords for an email used to pause
// it for everyone, so anyone who knew the address could keep its owner out.
#[tokio::test]
async fn wrong_logins_from_one_address_do_not_lock_out_another() {
  const EMAIL: &str = "admin@dopbase.com";
  const ATTACKER: &str = "198.51.100.7:4000";
  let (_directory, state, router) = test_app().await;
  bootstrap_admin(&state, &router).await;
  for _ in 0..5 {
    let (status, _, headers) = login_from(&router, ATTACKER, EMAIL, "wrong-password").await;
    assert_eq!(status, 401);
    assert!(headers.get(header::RETRY_AFTER).is_none());
  }
  // That address is paused, even with the right password, and is told for
  // how long.
  let (status, body, headers) = login_from(&router, ATTACKER, EMAIL, "correct-horse-123").await;
  assert_eq!(status, 429, "{body}");
  let wait: u64 = headers[header::RETRY_AFTER]
    .to_str()
    .unwrap()
    .parse()
    .unwrap();
  assert!((1..=300).contains(&wait), "{wait}");
  // Another port on the same address is the same client.
  let (status, _, _) = login_from(&router, "198.51.100.7:4001", EMAIL, "correct-horse-123").await;
  assert_eq!(status, 429);

  // The owner, somewhere else, still gets in, with a full count of their own.
  let (status, body, _) = login_from(&router, "203.0.113.9:4000", EMAIL, "wrong-password").await;
  assert_eq!(status, 401);
  assert_eq!(
    body["error"]["AUTHENTICATION_INVALID"],
    "Email or password is wrong."
  );
  let (status, body, _) = login_from(&router, "203.0.113.9:4000", EMAIL, "correct-horse-123").await;
  assert_eq!(status, 200, "{body}");
  state.db.close().await;
}

// An email is the caller's to choose. One shaped like another client's
// budget key must not open that budget with the shared ceiling.
#[tokio::test]
async fn an_email_shaped_like_a_budget_key_gets_no_extra_tries() {
  let (_directory, state, router) = test_app().await;
  bootstrap_admin(&state, &router).await;
  let login = |email: &'static str| {
    let router = router.clone();
    async move {
      call(
        &router,
        "POST",
        "/api/v1/auth/login",
        None,
        Some(json!({"email":email,"password":"wrong-password","sessionKind":"cli"})),
      )
      .await
      .0
    }
  };
  // In-process requests carry no client address, so their bucket is
  // `unknown`. Whether or not the email is accepted, it opens nothing.
  let shaped = login("unknown:admin@dopbase.com").await;
  assert!(shaped == 401 || shaped == 422, "{shaped}");
  for _ in 0..5 {
    assert_eq!(login("admin@dopbase.com").await, 401);
  }
  assert_eq!(login("admin@dopbase.com").await, 429);
  state.db.close().await;
}

#[tokio::test]
async fn ipv6_clients_share_one_login_budget_per_64() {
  const EMAIL: &str = "admin@dopbase.com";
  let (_directory, state, router) = test_app().await;
  bootstrap_admin(&state, &router).await;
  for host in 1..=5 {
    let address = format!("[2001:db8:1:2::{host}]:4000");
    let (status, _, _) = login_from(&router, &address, EMAIL, "wrong-password").await;
    assert_eq!(status, 401);
  }
  // A new address in the same /64 is not a new client.
  let (status, _, _) = login_from(
    &router,
    "[2001:db8:1:2::99]:4000",
    EMAIL,
    "correct-horse-123",
  )
  .await;
  assert_eq!(status, 429);
  let (status, _, _) = login_from(
    &router,
    "[2001:db8:1:3::1]:4000",
    EMAIL,
    "correct-horse-123",
  )
  .await;
  assert_eq!(status, 200);
  state.db.close().await;
}

#[tokio::test]
async fn wrong_logins_spread_over_many_addresses_still_run_out() {
  const EMAIL: &str = "admin@dopbase.com";
  let (_directory, state, router) = test_app().await;
  bootstrap_admin(&state, &router).await;
  // The first miss opens the budget every address shares for this email.
  let (status, _, _) = login_from(&router, "198.51.100.1:4000", EMAIL, "wrong-password").await;
  assert_eq!(status, 401);
  // Stand in for the other 48 misses of a flood from many addresses.
  let shared = format!("login-all:{EMAIL}");
  for _ in 0..48 {
    state.rate_limiter.failure(&shared).await;
  }
  // One miss before the ceiling, a fresh address is told so.
  let (status, body, _) = login_from(&router, "198.51.100.2:4000", EMAIL, "wrong-password").await;
  assert_eq!(status, 401);
  assert_eq!(
    body["error"]["AUTHENTICATION_INVALID"],
    "Email or password is wrong."
  );
  // Fifty misses in the window: the email pauses for everyone.
  let (status, body, headers) =
    login_from(&router, "203.0.113.9:4000", EMAIL, "correct-horse-123").await;
  assert_eq!(status, 429, "{body}");
  assert!(headers.get(header::RETRY_AFTER).is_some());
  // Another email is not held back.
  let (status, _, _) = login_from(
    &router,
    "203.0.113.9:4000",
    "ghost@dopbase.com",
    "wrong-password",
  )
  .await;
  assert_eq!(status, 401);
  state.db.close().await;
}

#[tokio::test]
async fn security_headers_are_applied_to_every_response() {
  let (_directory, state, router, _token, _environment_id) = admin_environment().await;
  let (status, _, headers) = call(&router, "GET", "/api/v1/health", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
  assert_eq!(headers.get("x-frame-options").unwrap(), "DENY");
  assert_eq!(headers.get("referrer-policy").unwrap(), "no-referrer");
  assert!(
    headers
      .get("content-security-policy")
      .unwrap()
      .to_str()
      .unwrap()
      .contains("frame-ancestors 'none'")
  );
  // API responses must never be cacheable.
  assert_eq!(headers.get("cache-control").unwrap(), "no-store");
  // Non-API responses keep the hardening headers but their own caching.
  let (status, _, headers) = call(&router, "GET", "/", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
  assert_eq!(headers.get("cache-control").unwrap(), "no-cache");
  state.db.close().await;
}

const TEST_PROJECTS: app::services::error_reporting::Projects =
  app::services::error_reporting::Projects {
    server: "https://key@o1.ingest.sentry.test/1",
    ui: "https://key@o1.ingest.sentry.test/2",
  };

/// A router over the same instance with error reporting on or off.
fn with_error_reporting(
  state: &app::state::AppState,
  error_reporting: Option<app::services::error_reporting::Projects>,
) -> Router {
  let mut config = (*state.config).clone();
  config.error_reporting = error_reporting;
  let mut state = state.clone();
  state.config = std::sync::Arc::new(config);
  server::router(state)
}

async fn content_security_policy(router: &Router) -> String {
  let (_, _, headers) = call(router, "GET", "/", None, None).await;
  headers
    .get("content-security-policy")
    .unwrap()
    .to_str()
    .unwrap()
    .to_owned()
}

#[tokio::test]
async fn the_web_ui_may_reach_its_sentry_project_when_error_reporting_is_on() {
  let (_directory, state, _router) = test_app().await;
  let policy = content_security_policy(&with_error_reporting(&state, Some(TEST_PROJECTS))).await;
  assert!(
    policy.contains("connect-src 'self' https://o1.ingest.sentry.test;"),
    "{policy}"
  );
  // Only the ingest origin is added; the UI starts no workers.
  assert!(!policy.contains("worker-src"), "{policy}");
  state.db.close().await;
}

#[tokio::test]
async fn the_web_ui_reaches_only_its_own_server_when_error_reporting_is_off() {
  let (_directory, state, _router) = test_app().await;
  let policy = content_security_policy(&with_error_reporting(&state, None)).await;
  assert!(policy.contains("connect-src 'self';"), "{policy}");
  state.db.close().await;
}

#[tokio::test]
async fn a_ui_dsn_that_does_not_parse_keeps_the_strict_policy() {
  let (_directory, state, _router) = test_app().await;
  let projects = app::services::error_reporting::Projects {
    ui: "not a dsn",
    ..TEST_PROJECTS
  };
  let policy = content_security_policy(&with_error_reporting(&state, Some(projects))).await;
  assert!(policy.contains("connect-src 'self';"), "{policy}");
  state.db.close().await;
}

#[tokio::test]
async fn bootstrap_status_gives_the_web_ui_its_sentry_project_when_reporting_is_on() {
  let (_directory, state, _router) = test_app().await;
  let (status, body, _) = call(
    &with_error_reporting(&state, Some(TEST_PROJECTS)),
    "GET",
    "/api/v1/bootstrap/status",
    None,
    None,
  )
  .await;
  assert_eq!(status, 200);
  let reporting = &body["data"]["errorReporting"];
  assert_eq!(reporting["dsn"], TEST_PROJECTS.ui);
  assert_eq!(
    reporting["release"],
    app::services::error_reporting::RELEASE
  );
  state.db.close().await;
}

#[tokio::test]
async fn bootstrap_status_names_no_sentry_project_when_reporting_is_off() {
  let (_directory, state, _router) = test_app().await;
  let (status, body, _) = call(
    &with_error_reporting(&state, None),
    "GET",
    "/api/v1/bootstrap/status",
    None,
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(body["data"], json!({"state": "setupRequired"}));
  state.db.close().await;
}

#[tokio::test]
async fn runner_tokens_expire_in_90_days_by_default_and_within_a_year() {
  let (_directory, state, router, admin, environment_id) = admin_environment().await;
  let path = format!("/api/v1/environments/{environment_id}/tokens");
  let (status, created, _) = call(
    &router,
    "POST",
    &path,
    Some(&admin),
    Some(json!({"name":"short","role":"runner","expiresIn":"1h"})),
  )
  .await;
  assert_eq!(status, 201);
  assert!(created["data"]["token"]["expiresAt"].is_string());
  let runner = created["data"]["plaintextToken"].as_str().unwrap();
  let token_id = created["data"]["token"]["id"].as_str().unwrap();
  let runtime = format!("/api/v1/environments/{environment_id}/secrets/runtime");
  let (status, _, _) = call(&router, "GET", &runtime, Some(runner), None).await;
  assert_eq!(status, 200);
  sqlx::query("UPDATE runner_tokens SET expires_at=? WHERE id=?")
    .bind((chrono::Utc::now() - chrono::Duration::seconds(1)).to_rfc3339())
    .bind(token_id)
    .execute(state.db.pool())
    .await
    .unwrap();
  let (status, _, _) = call(&router, "GET", &runtime, Some(runner), None).await;
  assert_eq!(status, 401);
  let (status, counts, _) = call(&router, "GET", "/api/v1/status", Some(&admin), None).await;
  assert_eq!(status, 200);
  assert_eq!(counts["data"]["activeRunnerTokens"], 0);

  let (status, default, _) = call(
    &router,
    "POST",
    &path,
    Some(&admin),
    Some(json!({"name":"default","role":"runner"})),
  )
  .await;
  assert_eq!(status, 201);
  let expires =
    chrono::DateTime::parse_from_rfc3339(default["data"]["token"]["expiresAt"].as_str().unwrap())
      .unwrap();
  let days = (expires.with_timezone(&chrono::Utc) - chrono::Utc::now()).num_hours() / 24;
  assert_eq!(days, 89, "a default runner token lives 90 days");
  let (status, _, _) = call(
    &router,
    "POST",
    &path,
    Some(&admin),
    Some(json!({"name":"limit","role":"runner","expiresIn":"365d"})),
  )
  .await;
  assert_eq!(status, 201);
  for (name, expires_in) in [("too-long", "366d"), ("forever", "never")] {
    let (status, body, _) = call(
      &router,
      "POST",
      &path,
      Some(&admin),
      Some(json!({"name":name,"role":"runner","expiresIn":expires_in})),
    )
    .await;
    assert_eq!(status, 400, "{expires_in}");
    assert!(body["error"]["EXPIRY_INVALID"].is_string(), "{expires_in}");
  }

  // A session that hasn't confirmed recently can't mint one.
  sqlx::query("UPDATE sessions SET recent_auth_at = $1")
    .bind((chrono::Utc::now() - chrono::Duration::hours(2)).to_rfc3339())
    .execute(state.db.pool())
    .await
    .unwrap();
  let (status, body, _) = call(
    &router,
    "POST",
    &path,
    Some(&admin),
    Some(json!({"name":"stale","role":"runner"})),
  )
  .await;
  assert_eq!(status, 403);
  assert!(body["error"]["RECENT_AUTHENTICATION_REQUIRED"].is_string());
  state.db.close().await;
}

#[tokio::test]
async fn disabled_web_ui_blocks_pages_and_assets_but_keeps_cli_api_and_optional_docs() {
  for docs_enabled in [false, true] {
    let (_directory, state, router) = test_app_with_ui(docs_enabled, false).await;
    for path in [
      "/",
      "/index.html",
      "/login",
      "/setup",
      "/projects/example/settings",
      "/favicon.svg",
      "/missing.js",
    ] {
      let (status, body, headers) = call(&router, "GET", path, None, None).await;
      assert_eq!(status, 404, "{path}");
      assert_eq!(headers[header::CONTENT_TYPE], "application/json");
      assert_eq!(
        body,
        json!({"success":false,"error":{"REQUEST_INVALID":"The requested route was not found."}})
      );
      assert_eq!(headers["x-content-type-options"], "nosniff");
    }
    let (status, body, _) = call(&router, "GET", "/api/v1/missing", None, None).await;
    assert_eq!(status, 404);
    assert_eq!(
      body["error"]["REQUEST_INVALID"],
      "The requested API route was not found."
    );
    assert_eq!(get(&router, "/api/v1/health").await.status(), 200);
    assert_eq!(
      get(&router, "/api/docs/").await.status(),
      if docs_enabled { 200 } else { 404 }
    );
    assert_eq!(
      get(&router, "/api/v1/openapi.json").await.status(),
      if docs_enabled { 200 } else { 404 }
    );
    let setup = state.setup.read().await.token.clone().unwrap();
    let (status, _, _) = call(
      &router,
      "POST",
      "/api/v1/bootstrap/admin",
      None,
      Some(json!({"setupToken":setup,"email":"admin@dopbase.com","password":"correct-horse-123"})),
    )
    .await;
    assert_eq!(status, 201);
    let (status, login, _) = call(
      &router,
      "POST",
      "/api/v1/auth/login",
      None,
      Some(json!({"email":"admin@dopbase.com","password":"correct-horse-123","sessionKind":"cli"})),
    )
    .await;
    assert_eq!(status, 200);
    let token = login["data"]["token"].as_str().unwrap();
    let (status, _, _) = call(
      &router,
      "POST",
      "/api/v1/projects",
      Some(token),
      Some(json!({"name":"cli-only"})),
    )
    .await;
    assert_eq!(status, 201);
    state.db.close().await;
  }
}

#[path = "modules/agents/agents.rs"]
mod agents;
#[path = "modules/audit/scope.rs"]
mod audit_scope;
#[path = "modules/auth/cli_device.rs"]
mod auth_cli_device;
#[path = "modules/auth/launch.rs"]
mod auth_launch;
#[path = "modules/auth/passwords.rs"]
mod auth_passwords;
#[path = "modules/auth/sessions.rs"]
mod auth_sessions;
#[path = "modules/bootstrap/setup_token.rs"]
mod bootstrap_setup_token;
#[path = "modules/grants/access.rs"]
mod grants_access;
#[path = "modules/groups/members.rs"]
mod groups_members;
#[path = "modules/groups/update.rs"]
mod groups_update;
#[path = "modules/instance/factory_reset.rs"]
mod instance_factory_reset;
#[path = "modules/instance/status.rs"]
mod instance_status;
#[path = "middlewares/cli_version.rs"]
mod middlewares_cli_version;
#[path = "middlewares/error_reporting.rs"]
mod middlewares_error_reporting;
#[path = "support/permissions.rs"]
mod permissions;
#[path = "modules/roles/custom.rs"]
mod roles_custom;
#[path = "modules/roles/settings.rs"]
mod roles_settings;
#[path = "modules/runtime/secrets.rs"]
mod runtime_secrets;
#[path = "modules/secrets/checks.rs"]
mod secrets_checks;
#[path = "modules/secrets/compare.rs"]
mod secrets_compare;
#[path = "modules/secrets/copy.rs"]
mod secrets_copy;
#[path = "modules/secrets/export.rs"]
mod secrets_export;
#[path = "modules/secrets/files.rs"]
mod secrets_files;
#[path = "modules/secrets/generate.rs"]
mod secrets_generate;
#[path = "modules/secrets/import.rs"]
mod secrets_import;
#[path = "modules/secrets/references.rs"]
mod secrets_references;
#[path = "modules/secrets/versions.rs"]
mod secrets_versions;
#[path = "modules/sso/attacks.rs"]
mod sso_attacks;
#[path = "modules/sso/login.rs"]
mod sso_login;
#[path = "modules/sso/passwords.rs"]
mod sso_passwords;
#[path = "modules/sso/presets.rs"]
mod sso_presets;
#[path = "modules/sso/refusals.rs"]
mod sso_refusals;
#[path = "modules/tokens/names.rs"]
mod tokens_names;
#[path = "modules/tokens/personal/refusals.rs"]
mod tokens_personal_refusals;
#[path = "modules/tokens/personal/tokens.rs"]
mod tokens_personal_tokens;
#[path = "modules/tokens/runner.rs"]
mod tokens_runner;
#[path = "modules/users/changes.rs"]
mod users_changes;
#[path = "modules/users/lifecycle.rs"]
mod users_lifecycle;
#[path = "modules/users/limit.rs"]
mod users_limit;

#[tokio::test]
async fn audit_records_store_the_client_ip_through_trusted_proxies_only() {
  use axum::extract::ConnectInfo;
  use std::net::SocketAddr;

  let directory = TempDir::new().unwrap();
  let config = ServerConfig {
    data_dir: directory.path().to_path_buf(),
    database_url: format!("sqlite://{}", directory.path().join("dopbase.db").display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: directory.path().join("master.key"),
    },
    trusted_proxies: vec!["10.0.0.0/8".parse().unwrap()],
    features: app::services::features::Features::all(),
    ..ServerConfig::default()
  };
  let state = server::build_setup_state(config).await.unwrap();
  let router = server::router(state.clone());
  let token = bootstrap_admin(&state, &router).await;

  // Each request carries the connection's peer address, as the real server
  // supplies it, plus a forwarding header naming another address.
  let create = |peer: &str, name: &str| {
    let mut request = Request::builder()
      .method("POST")
      .uri("/api/v1/projects")
      .header(header::AUTHORIZATION, format!("Bearer {token}"))
      .header(header::CONTENT_TYPE, "application/json")
      .header("x-forwarded-for", "198.51.100.9, 203.0.113.7")
      .body(Body::from(json!({ "name": name }).to_string()))
      .unwrap();
    request
      .extensions_mut()
      .insert(ConnectInfo(peer.parse::<SocketAddr>().unwrap()));
    router.clone().oneshot(request)
  };
  assert_eq!(
    create("10.0.0.2:40000", "via-proxy")
      .await
      .unwrap()
      .status(),
    201
  );
  assert_eq!(
    create("192.0.2.50:40000", "direct").await.unwrap().status(),
    201
  );

  let ip_for = |name: &'static str| {
    let pool = state.db.pool().clone();
    async move {
      sqlx::query_scalar::<_, Option<String>>(
        "SELECT ip_address FROM audit_events WHERE action='project.created' AND json_extract(metadata,'$.name')=?",
      )
      .bind(name)
      .fetch_one(&pool)
      .await
      .unwrap()
    }
  };
  // Behind a trusted proxy the nearest untrusted hop is the client; a
  // direct client cannot choose its address by sending the header.
  assert_eq!(ip_for("via-proxy").await.as_deref(), Some("203.0.113.7"));
  assert_eq!(ip_for("direct").await.as_deref(), Some("192.0.2.50"));

  // The list API returns it, and it is covered by the chain's hashes.
  let (status, page, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events?limit=5",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert!(
    page["data"]["items"]
      .as_array()
      .unwrap()
      .iter()
      .any(|item| item["ipAddress"] == "203.0.113.7"),
    "{page}"
  );
  let report = app::services::audit_chain::verify(state.db.pool())
    .await
    .unwrap();
  assert!(report.ok, "chain broke: {:?}", report.broken);
  state.db.close().await;
}
