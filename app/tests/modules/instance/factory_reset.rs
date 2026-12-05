use super::agents::agent;
use super::grants_access::{Person, grant, instance, send};
use super::*;

const RESET: &str = "/api/v1/instance/factory-reset";

fn reset_request(
  password: &str,
  confirmation: &str,
  acknowledged: bool,
) -> Value {
  json!({
    "currentPassword": password,
    "confirmation": confirmation,
    "acknowledged": acknowledged,
  })
}

async fn project_count(state: &app::state::AppState) -> i64 {
  sqlx::query_scalar("SELECT COUNT(*) FROM projects")
    .fetch_one(state.db.pool())
    .await
    .unwrap()
}

async fn put_secret(
  router: &Router,
  root: &Person,
  environment: &str,
  key: &str,
) {
  let (status, body) = send(
    router,
    "PUT",
    &format!("/api/v1/environments/{environment}/secrets/{key}"),
    root.cli(),
    Some(json!({ "value": "s3cr3t" })),
  )
  .await;
  assert_eq!(status, 200, "{body}");
}

async fn create_backup(
  router: &Router,
  root: &Person,
  name: &str,
) {
  let (status, body) = send(
    router,
    "POST",
    "/api/v1/backups",
    root.cli(),
    Some(json!({ "name": name })),
  )
  .await;
  assert_eq!(status, 201, "{body}");
}

#[tokio::test]
async fn the_reset_preview_counts_everything_a_reset_deletes() {
  let (_dir, state, router) = test_app().await;
  let (root, environments) = instance(&state, &router).await;
  let dev = &environments["payments/dev"];
  put_secret(&router, &root, dev, "API_KEY").await;
  put_secret(&router, &root, dev, "DB_URL").await;
  put_secret(&router, &root, dev, "SMTP_HOST").await;
  put_secret(&router, &root, dev, "SMTP_PASSWORD").await;
  let (status, body) = send(
    &router,
    "POST",
    &format!("/api/v1/environments/{dev}/tokens"),
    root.cli(),
    Some(json!({"name":"deploy","role":"runner"})),
  )
  .await;
  assert_eq!(status, 201, "{body}");
  let bot = agent(&router, &root, "deploy-bot").await;
  let (status, body) = grant(
    &router,
    &root,
    ("agent", &bot),
    ("project", Some("payments")),
    "read",
  )
  .await;
  assert_eq!(status, 200, "{body}");
  let (status, body) = send(
    &router,
    "POST",
    &format!("/api/v1/agents/{bot}/tokens"),
    root.browser(),
    Some(json!({"name":"ci","level":"read"})),
  )
  .await;
  assert_eq!(status, 201, "{body}");
  create_backup(&router, &root, "before-reset").await;

  let (status, body) = send(&router, "GET", RESET, root.browser(), None).await;

  assert_eq!(status, 200, "{body}");
  assert_eq!(
    body["data"],
    json!({
      "users": 1,
      "projects": 2,
      "environments": 3,
      "secrets": 4,
      "runnerTokens": 1,
      "backups": 1,
      "aiAgents": 1,
      "agentTokens": 1,
    })
  );
  state.db.close().await;
}

#[tokio::test]
async fn the_reset_preview_needs_a_root_browser_session() {
  let (_dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;

  let (status, body) = send(&router, "GET", RESET, root.cli(), None).await;

  assert_eq!(status, 403, "{body}");
  state.db.close().await;
}

#[tokio::test]
async fn a_reset_without_the_typed_confirmation_wipes_nothing() {
  let (_dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;

  for request in [
    reset_request("correct-horse-123", "factory reset", true),
    reset_request("correct-horse-123", "FACTORY RESET", false),
  ] {
    let (status, body) = send(&router, "POST", RESET, root.browser(), Some(request)).await;
    assert_eq!(status, 400, "{body}");
    assert!(
      body["error"].get("RESET_CONFIRMATION_REQUIRED").is_some(),
      "{body}"
    );
  }
  assert_eq!(project_count(&state).await, 2);
  state.db.close().await;
}

#[tokio::test]
async fn a_reset_with_the_wrong_root_password_wipes_nothing() {
  let (_dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;

  let (status, body) = send(
    &router,
    "POST",
    RESET,
    root.browser(),
    Some(reset_request("wrong-password", "FACTORY RESET", true)),
  )
  .await;

  assert_eq!(status, 401, "{body}");
  assert!(
    body["error"].get("AUTHENTICATION_INVALID").is_some(),
    "{body}"
  );
  assert_eq!(project_count(&state).await, 2);
  state.db.close().await;
}

#[tokio::test]
async fn wrong_reset_passwords_use_up_the_reverification_budget() {
  let (_dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;
  let wrong = reset_request("wrong-password", "FACTORY RESET", true);
  for _ in 0..5 {
    let (status, body) = send(&router, "POST", RESET, root.browser(), Some(wrong.clone())).await;
    assert_eq!(status, 401, "{body}");
  }

  // Even the right password is refused until the budget comes back.
  let (status, body) = send(
    &router,
    "POST",
    RESET,
    root.browser(),
    Some(reset_request("correct-horse-123", "FACTORY RESET", true)),
  )
  .await;

  assert_eq!(status, 429, "{body}");
  assert!(body["error"].get("RATE_LIMITED").is_some(), "{body}");
  assert_eq!(project_count(&state).await, 2);
  state.db.close().await;
}

#[tokio::test]
async fn a_second_reset_is_refused_while_one_is_running() {
  let (_dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;
  state
    .maintenance
    .store(true, std::sync::atomic::Ordering::SeqCst);

  let (status, body) = send(
    &router,
    "POST",
    RESET,
    root.browser(),
    Some(reset_request("correct-horse-123", "FACTORY RESET", true)),
  )
  .await;

  assert_eq!(status, 409, "{body}");
  assert!(body["error"].get("RESET_IN_PROGRESS").is_some(), "{body}");
  assert_eq!(project_count(&state).await, 2);
  state.db.close().await;
}

#[tokio::test]
async fn a_reset_deletes_the_backups_and_keeps_other_files() {
  let (dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;
  create_backup(&router, &root, "nightly").await;
  let backups = dir.path().join("backups");
  std::fs::write(backups.join("notes.txt"), b"keep me").unwrap();

  let (status, body) = send(
    &router,
    "POST",
    RESET,
    root.browser(),
    Some(reset_request("correct-horse-123", "FACTORY RESET", true)),
  )
  .await;

  assert_eq!(status, 200, "{body}");
  let mut left: Vec<String> = std::fs::read_dir(&backups)
    .unwrap()
    .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
    .collect();
  left.sort();
  assert_eq!(left, ["notes.txt"]);
  state.db.close().await;
}

// The next start runs the wipe again, so until then the server must stay
// in maintenance with setup closed.
#[cfg(unix)]
#[tokio::test]
async fn a_reset_that_cannot_remove_a_backup_stays_in_maintenance() {
  if !crate::permissions::enforced() {
    return;
  }
  use std::os::unix::fs::PermissionsExt;
  let (dir, state, router) = test_app().await;
  let (root, _) = instance(&state, &router).await;
  create_backup(&router, &root, "nightly").await;
  let backups = dir.path().join("backups");
  std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(0o500)).unwrap();

  let (status, body) = send(
    &router,
    "POST",
    RESET,
    root.browser(),
    Some(reset_request("correct-horse-123", "FACTORY RESET", true)),
  )
  .await;

  std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(0o700)).unwrap();
  assert_eq!(status, 500, "{body}");
  assert!(state.maintenance.load(std::sync::atomic::Ordering::SeqCst));
  assert!(state.setup.read().await.token.is_none());
  state.db.close().await;
}
