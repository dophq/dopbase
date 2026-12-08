use app::modules::backups::service::{sanitize_key, sanitize_name};
use app::{config::ServerConfig, server};
use axum::{
  Router,
  body::{Body, to_bytes},
  http::{Request, header},
};
use chrono::Utc;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

async fn test_app() -> (TempDir, app::state::AppState, Router) {
  let directory = TempDir::new().unwrap();
  let database = directory.path().join("dopbase.db");
  let config = ServerConfig {
    data_dir: directory.path().to_path_buf(),
    database_url: format!("sqlite://{}", database.display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: directory.path().join("master.key"),
    },
    docs_enabled: true,
    features: app::services::features::Features::all(),
    // Re-authentication is off by default; these tests check the prompt.
    reauth_interval_minutes: 10,
    ..ServerConfig::default()
  };
  let state = server::build_setup_state(config).await.unwrap();
  let router = server::router(state.clone());
  (directory, state, router)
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

async fn call_raw(
  router: &Router,
  method: &str,
  path: &str,
  token: Option<&str>,
) -> (u16, Vec<u8>, axum::http::HeaderMap) {
  let mut builder = Request::builder().method(method).uri(path);
  if let Some(token) = token {
    builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
  }
  let request = builder.body(Body::empty()).unwrap();
  let response = router.clone().oneshot(request).await.unwrap();
  let status = response.status().as_u16();
  let headers = response.headers().clone();
  let bytes = to_bytes(response.into_body(), usize::MAX)
    .await
    .unwrap()
    .to_vec();
  (status, bytes, headers)
}

async fn admin_setup() -> (TempDir, app::state::AppState, Router, String) {
  let (directory, state, router) = test_app().await;
  let setup = state.setup.read().await.token.clone().unwrap();
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/bootstrap/admin",
    None,
    Some(
      json!({"setupToken": setup, "email": "admin@dopbase.com", "password": "correct-horse-123"}),
    ),
  )
  .await;
  assert_eq!(status, 201);
  let (_, login, _) = call(
    &router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(
      json!({"email": "admin@dopbase.com", "password": "correct-horse-123", "sessionKind": "cli"}),
    ),
  )
  .await;
  let token = login["data"]["token"].as_str().unwrap().to_owned();
  (directory, state, router, token)
}

#[tokio::test]
async fn backup_and_restore_lifecycle() {
  let (dir, state, router, token) = admin_setup().await;

  // 1. Create a project and environment with secrets
  let (status, project, _) = call(
    &router,
    "POST",
    "/api/v1/projects",
    Some(&token),
    Some(json!({"name": "backup-test-project"})),
  )
  .await;
  assert_eq!(status, 201);
  let project_id = project["data"]["id"].as_str().unwrap();

  let (status, env, _) = call(
    &router,
    "POST",
    &format!("/api/v1/projects/{project_id}/environments"),
    Some(&token),
    Some(json!({"name": "staging"})),
  )
  .await;
  assert_eq!(status, 201);
  let env_id = env["data"]["id"].as_str().unwrap();

  for value in ["first-key-000", "super-secret-key-123"] {
    let (status, _, _) = call(
      &router,
      "PUT",
      &format!("/api/v1/environments/{env_id}/secrets/API_KEY"),
      Some(&token),
      Some(json!({ "value": value })),
    )
    .await;
    assert_eq!(status, 200);
  }

  // Groups and grants are part of the snapshot.
  for statement in [
    "INSERT INTO accounts(id,kind,role_id,created_at,updated_at) VALUES('usr_teammate','user','rol_member','t','t')",
    "INSERT INTO users(id,email) VALUES('usr_teammate','teammate@dopbase.com')",
    "INSERT INTO groups(id,name,created_at,updated_at) VALUES('grp_backend','Backend','t','t')",
    "INSERT INTO group_members(group_id,account_id,created_at) VALUES('grp_backend','usr_teammate','t')",
  ] {
    sqlx::query(statement)
      .execute(state.db.pool())
      .await
      .unwrap();
  }
  sqlx::query("INSERT INTO grants(id,group_id,scope,project_id,environment_id,level,created_at,updated_at) VALUES('grt_backend','grp_backend','environment',(SELECT project_id FROM environments WHERE id = ?1),?1,'read','t','t')")
    .bind(env_id)
    .execute(state.db.pool())
    .await
    .unwrap();

  // 2. Initialize new backup with custom name
  let (status, create_res, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({"name": "snapshot_v1"})),
  )
  .await;
  assert_eq!(status, 201);
  assert_eq!(create_res["data"]["key"], "snapshot_v1.dop");
  assert!(create_res["data"]["size"].as_u64().unwrap() > 0);

  // 3. List backups
  let (status, list_res, _) = call(&router, "GET", "/api/v1/backups", Some(&token), None).await;
  assert_eq!(status, 200);
  let list = list_res["data"].as_array().unwrap();
  assert_eq!(list.len(), 1);
  assert_eq!(list[0]["key"], "snapshot_v1.dop");

  // 4. Download backup
  let (status, raw_bytes, headers) = call_raw(
    &router,
    "GET",
    "/api/v1/backups/snapshot_v1.dop",
    Some(&token),
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(
    headers.get(header::CONTENT_DISPOSITION).unwrap(),
    "attachment; filename=\"snapshot_v1.dop\""
  );
  assert!(!raw_bytes.is_empty());
  assert!(raw_bytes.starts_with(b"DOPBASE_BK1\0"));

  // 5. Test tamper resistance
  let mut tampered = raw_bytes.clone();
  let last = tampered.len() - 1;
  tampered[last] ^= 0xFF;
  // Decrypting tampered should fail
  assert!(state.crypto.decrypt_backup(&tampered).is_err());

  // 6. Modify secret and add a new secret after backup was taken
  let (status, _, _) = call(
    &router,
    "PUT",
    &format!("/api/v1/environments/{env_id}/secrets/API_KEY"),
    Some(&token),
    Some(json!({"value": "MODIFIED_KEY_VALUE"})),
  )
  .await;
  assert_eq!(status, 200);

  let (status, _, _) = call(
    &router,
    "PUT",
    &format!("/api/v1/environments/{env_id}/secrets/NEW_SECRET"),
    Some(&token),
    Some(json!({"value": "temporary"})),
  )
  .await;
  assert_eq!(status, 200);

  sqlx::query("DELETE FROM groups")
    .execute(state.db.pool())
    .await
    .unwrap();

  // 7. Restore from backup
  let (status, restore_res, _) = call(
    &router,
    "POST",
    "/api/v1/backups/snapshot_v1.dop/restore",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(restore_res["data"]["restored"], true);

  let restored_audit_history: i64 =
    sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE environment_id = ?")
      .bind(env_id)
      .fetch_one(state.db.pool())
      .await
      .unwrap();
  assert!(restored_audit_history > 0);

  // The audit log written after the snapshot is archived, not lost, and the
  // restore record names where the replaced chain ended.
  let archives = std::fs::read_dir(dir.path().join("audit-archive"))
    .unwrap()
    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
    .filter(|name| name.starts_with("pre-restore-"))
    .collect::<Vec<_>>();
  assert_eq!(archives.len(), 1, "{archives:?}");
  let archived =
    std::fs::read_to_string(dir.path().join("audit-archive").join(&archives[0])).unwrap();
  assert!(
    archived.contains("NEW_SECRET"),
    "post-snapshot events must be archived"
  );
  let restored: String = sqlx::query_scalar(
    "SELECT metadata FROM audit_events WHERE action='backup.restored' ORDER BY seq DESC LIMIT 1",
  )
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  let restored: Value = serde_json::from_str(&restored).unwrap();
  assert_eq!(restored["archive"], archives[0].as_str());
  assert_eq!(
    restored["archivedRecords"].as_u64(),
    Some(archived.lines().count() as u64)
  );
  assert!(restored["previousHead"]["seq"].as_i64().unwrap() > 0);
  let (status, verified, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events/verify",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(verified["data"]["ok"], true, "{verified}");

  let access: (i64, i64, i64, i64) = sqlx::query_as(
    "SELECT (SELECT COUNT(*) FROM group_members WHERE group_id='grp_backend'), (SELECT COUNT(*) FROM grants WHERE id='grt_backend'), (SELECT COUNT(*) FROM roles WHERE builtin=1), (SELECT COUNT(*) FROM accounts WHERE is_root=1)",
  )
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  assert_eq!(access, (1, 1, 4, 1));

  // 8. Verify secrets are restored to their original snapshot state!
  let (status, reveal_res, _) = call(
    &router,
    "POST",
    &format!("/api/v1/environments/{env_id}/secrets/API_KEY/reveal"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(reveal_res["data"]["value"], "super-secret-key-123");

  // Version history comes back with the snapshot, so a restored secret can
  // still roll back to its earlier value.
  let (status, history, _) = call(
    &router,
    "GET",
    &format!("/api/v1/environments/{env_id}/secrets/API_KEY/versions"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(history["data"]["items"].as_array().unwrap().len(), 2);
  let (status, earlier, _) = call(
    &router,
    "POST",
    &format!("/api/v1/environments/{env_id}/secrets/API_KEY/versions/1/reveal"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(earlier["data"]["value"], "first-key-000");

  // Verify NEW_SECRET is gone (restored to point-in-time)
  let (status, _, _) = call(
    &router,
    "GET",
    &format!("/api/v1/environments/{env_id}/secrets/NEW_SECRET"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 404);

  // 9. Delete backup
  let (status, delete_res, _) = call(
    &router,
    "DELETE",
    "/api/v1/backups/snapshot_v1.dop",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(delete_res["data"]["deleted"], true);

  // 10. Verify list is now empty
  let (status, empty_res, _) = call(&router, "GET", "/api/v1/backups", Some(&token), None).await;
  assert_eq!(status, 200);
  assert_eq!(empty_res["data"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn backup_upload_and_tamper_rejection() {
  let (_dir, _state, router, token) = admin_setup().await;

  // 1. Create a backup
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({"name": "upload_src"})),
  )
  .await;
  assert_eq!(status, 201);

  // 2. Download it
  let (status, raw_bytes, _) = call_raw(
    &router,
    "GET",
    "/api/v1/backups/upload_src.dop",
    Some(&token),
  )
  .await;
  assert_eq!(status, 200);

  // 3. Upload valid backup with a new filename
  let boundary = "---------------------------974767299852498929531610575";
  let mut body = Vec::new();
  body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"uploaded_copy.dop\"\r\n",
  );
  body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body.extend_from_slice(&raw_bytes);
  body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req = Request::builder()
    .method("POST")
    .uri("/api/v1/backups/upload")
    .header(header::AUTHORIZATION, format!("Bearer {token}"))
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body))
    .unwrap();

  let res = router.clone().oneshot(req).await.unwrap();
  assert_eq!(res.status().as_u16(), 201);

  // Verify it appears in list
  let (status, list_res, _) = call(&router, "GET", "/api/v1/backups", Some(&token), None).await;
  assert_eq!(status, 200);
  let keys: Vec<_> = list_res["data"]
    .as_array()
    .unwrap()
    .iter()
    .map(|item| item["key"].as_str().unwrap())
    .collect();
  assert!(keys.contains(&"uploaded_copy.dop"));

  // 4. Upload corrupted/tampered bytes -> should return 400 Bad Request
  let mut corrupted = raw_bytes.clone();
  corrupted[15] ^= 0xAA;
  let mut body_corrupt = Vec::new();
  body_corrupt.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  body_corrupt.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"corrupt.dop\"\r\n",
  );
  body_corrupt.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body_corrupt.extend_from_slice(&corrupted);
  body_corrupt.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req_corrupt = Request::builder()
    .method("POST")
    .uri("/api/v1/backups/upload")
    .header(header::AUTHORIZATION, format!("Bearer {token}"))
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body_corrupt))
    .unwrap();

  let res_corrupt = router.clone().oneshot(req_corrupt).await.unwrap();
  assert_eq!(res_corrupt.status().as_u16(), 400);
}

#[tokio::test]
async fn bootstrap_restore_lifecycle() {
  // 1. Create source server with admin and a secret
  let (dir1, _state1, router1, token1) = admin_setup().await;
  let (_, project_res, _) = call(
    &router1,
    "POST",
    "/api/v1/projects",
    Some(&token1),
    Some(json!({ "name": "bootstrapped-app" })),
  )
  .await;
  let project_id = project_res["data"]["id"].as_str().unwrap();

  let (_, env_res, _) = call(
    &router1,
    "POST",
    &format!("/api/v1/projects/{project_id}/environments"),
    Some(&token1),
    Some(json!({ "name": "production" })),
  )
  .await;
  let env_id = env_res["data"]["id"].as_str().unwrap();

  let _ = call(
    &router1,
    "POST",
    &format!("/api/v1/environments/{env_id}/secrets"),
    Some(&token1),
    Some(json!({ "key": "DATABASE_URL", "value": "postgres://prod/db" })),
  )
  .await;

  // Create backup and download raw bytes
  let (_, backup_res, _) = call(
    &router1,
    "POST",
    "/api/v1/backups",
    Some(&token1),
    Some(json!({ "name": "initial_seed" })),
  )
  .await;
  let key = backup_res["data"]["key"].as_str().unwrap();
  let (status, raw_bytes, _) = call_raw(
    &router1,
    "GET",
    &format!("/api/v1/backups/{key}"),
    Some(&token1),
  )
  .await;
  assert_eq!(status, 200);

  // 2. Create brand-new uninitialized server sharing the same master key
  let dir2 = TempDir::new().unwrap();
  let db2 = dir2.path().join("dopbase.db");
  let key_path = dir1.path().join("master.key"); // use same master key
  let config2 = ServerConfig {
    data_dir: dir2.path().to_path_buf(),
    database_url: format!("sqlite://{}", db2.display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: key_path,
    },
    docs_enabled: true,
    features: app::services::features::Features::all(),
    ..ServerConfig::default()
  };
  let state2 = server::build_setup_state(config2).await.unwrap();
  let router2 = server::router(state2.clone());
  let setup_token2 = state2.setup.read().await.token.clone().unwrap();

  // Confirm server2 is in setupRequired state
  let (status, status_res, _) = call(&router2, "GET", "/api/v1/bootstrap/status", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(status_res["data"]["state"], "setupRequired");

  // 3. Post backup to /api/v1/bootstrap/restore
  let boundary = "---------------------------974767299852498929531610575";
  let mut body = Vec::new();
  body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  body.extend_from_slice(b"Content-Disposition: form-data; name=\"setup_token\"\r\n\r\n");
  body.extend_from_slice(setup_token2.as_bytes());
  body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"initial_seed.dop\"\r\n",
  );
  body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body.extend_from_slice(&raw_bytes);
  body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req = Request::builder()
    .method("POST")
    .uri("/api/v1/bootstrap/restore")
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body))
    .unwrap();

  let res = router2.clone().oneshot(req).await.unwrap();
  assert_eq!(res.status().as_u16(), 200);

  // Confirm server2 is now ready
  let (status, status_res2, _) =
    call(&router2, "GET", "/api/v1/bootstrap/status", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(status_res2["data"]["state"], "ready");

  // Sign in on server2 using the admin account restored from backup!
  let (status, login, _) = call(
    &router2,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(
      json!({"email": "admin@dopbase.com", "password": "correct-horse-123", "sessionKind": "cli"}),
    ),
  )
  .await;
  assert_eq!(status, 200);
  let token2 = login["data"]["token"].as_str().unwrap();

  // Verify restored project and secret
  let (status, projects_res, _) =
    call(&router2, "GET", "/api/v1/projects", Some(token2), None).await;
  assert_eq!(status, 200);
  let projects = projects_res["data"].as_array().unwrap();
  assert_eq!(projects.len(), 1);
  assert_eq!(projects[0]["name"], "bootstrapped-app");

  // 4. Attempting restore again on initialized server returns 409 Conflict
  let mut body_again = Vec::new();
  body_again.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  body_again.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"again.dop\"\r\n",
  );
  body_again.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body_again.extend_from_slice(&raw_bytes);
  body_again.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req_again = Request::builder()
    .method("POST")
    .uri("/api/v1/bootstrap/restore")
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body_again))
    .unwrap();

  let res_again = router2.clone().oneshot(req_again).await.unwrap();
  assert_eq!(res_again.status().as_u16(), 409);
}

#[tokio::test]
async fn bootstrap_restore_with_different_master_key() {
  let (dir1, state1, router1, token1) = admin_setup().await;

  // Single sign-on settings, whose client secret is encrypted with the
  // master key, and root's linked identity.
  let now = Utc::now().to_rfc3339();
  let (sso_ciphertext, sso_nonce) = state1
    .crypto
    .encrypt_master(
      b"sso-client-secret",
      &app::services::crypto::sso_client_secret_aad("sso_backup"),
    )
    .unwrap();
  sqlx::query("INSERT INTO sso_providers(id,preset,display_name,issuer,client_id,client_secret_ciphertext,client_secret_nonce,enabled,verified_at,created_at,updated_at) VALUES('sso_backup','generic','Acme SSO','https://idp.example.com','dopbase',?,?,1,?,?,?)")
    .bind(sso_ciphertext)
    .bind(sso_nonce)
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(state1.db.pool())
    .await
    .unwrap();
  sqlx::query("INSERT INTO user_identities(id,user_id,provider_id,issuer,subject,linked_via,created_at) SELECT 'idn_backup',id,'sso_backup','https://idp.example.com','root-subject','manual',? FROM accounts WHERE is_root=1")
    .bind(&now)
    .execute(state1.db.pool())
    .await
    .unwrap();

  // 1. Create secret on Server 1
  let (status, project, _) = call(
    &router1,
    "POST",
    "/api/v1/projects",
    Some(&token1),
    Some(json!({"name": "cross-server-app"})),
  )
  .await;
  assert_eq!(status, 201);
  let project_id = project["data"]["id"].as_str().unwrap();

  let (status, env, _) = call(
    &router1,
    "POST",
    &format!("/api/v1/projects/{project_id}/environments"),
    Some(&token1),
    Some(json!({"name": "production"})),
  )
  .await;
  assert_eq!(status, 201);
  let env_id = env["data"]["id"].as_str().unwrap();

  let (status, _, _) = call(
    &router1,
    "PUT",
    &format!("/api/v1/environments/{env_id}/secrets/DATABASE_URL"),
    Some(&token1),
    Some(json!({"value": "postgres://prod:secret@db.internal:5432/main"})),
  )
  .await;
  assert_eq!(status, 200);
  let (status, _, _) = call(
    &router1,
    "PUT",
    &format!("/api/v1/environments/{env_id}/secrets/DATABASE_URL"),
    Some(&token1),
    Some(json!({"value": "postgres://broken"})),
  )
  .await;
  assert_eq!(status, 200);

  // Download Server 1 backup
  let (status, backup_item, _) = call(
    &router1,
    "POST",
    "/api/v1/backups",
    Some(&token1),
    Some(json!({"name": "migration_snapshot"})),
  )
  .await;
  assert_eq!(status, 201);
  let backup_key = backup_item["data"]["key"].as_str().unwrap();

  let (status, raw_bytes, _) = call_raw(
    &router1,
    "GET",
    &format!("/api/v1/backups/{backup_key}"),
    Some(&token1),
  )
  .await;
  assert_eq!(status, 200);

  // Read Server 1 master key
  let server1_key_bytes = std::fs::read(dir1.path().join("master.key")).unwrap();

  // 2. Initialize fresh Server 2 with its OWN separate master key
  let dir2 = TempDir::new().unwrap();
  let db2 = dir2.path().join("dopbase.db");
  let server2_key_path = dir2.path().join("master.key");
  let config2 = ServerConfig {
    data_dir: dir2.path().to_path_buf(),
    database_url: format!("sqlite://{}", db2.display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: server2_key_path.clone(),
    },
    docs_enabled: true,
    features: app::services::features::Features::all(),
    ..ServerConfig::default()
  };
  let state2 = server::build_setup_state(config2).await.unwrap();
  let router2 = server::router(state2.clone());
  let setup_token2 = state2.setup.read().await.token.clone().unwrap();

  let server2_original_key = std::fs::read(&server2_key_path).unwrap();
  assert_ne!(server2_original_key, server1_key_bytes);

  // Confirm server2 is in setupRequired state
  let (status, status_res, _) = call(&router2, "GET", "/api/v1/bootstrap/status", None, None).await;
  assert_eq!(status, 200);
  assert_eq!(status_res["data"]["state"], "setupRequired");

  // Attempting to restore without master key fails with 400 BACKUP_KEY_REQUIRED
  let boundary = "---------------------------123456789012345678901234567";
  let mut fail_body = Vec::new();
  fail_body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  fail_body.extend_from_slice(b"Content-Disposition: form-data; name=\"setup_token\"\r\n\r\n");
  fail_body.extend_from_slice(setup_token2.as_bytes());
  fail_body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  fail_body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"migration.dop\"\r\n",
  );
  fail_body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  fail_body.extend_from_slice(&raw_bytes);
  fail_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req_fail = Request::builder()
    .method("POST")
    .uri("/api/v1/bootstrap/restore")
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(fail_body))
    .unwrap();
  let res_fail = router2.clone().oneshot(req_fail).await.unwrap();
  assert_eq!(res_fail.status().as_u16(), 400);

  // Now restore with both backup file AND server1's master key
  let mut restore_body = Vec::new();
  restore_body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  restore_body.extend_from_slice(b"Content-Disposition: form-data; name=\"setup_token\"\r\n\r\n");
  restore_body.extend_from_slice(setup_token2.as_bytes());
  restore_body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  restore_body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"migration.dop\"\r\n",
  );
  restore_body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  restore_body.extend_from_slice(&raw_bytes);
  restore_body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  restore_body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"master_key\"; filename=\"master.key\"\r\n",
  );
  restore_body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  restore_body.extend_from_slice(&server1_key_bytes);
  restore_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req_success = Request::builder()
    .method("POST")
    .uri("/api/v1/bootstrap/restore")
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(restore_body))
    .unwrap();
  let res_success = router2.clone().oneshot(req_success).await.unwrap();
  assert_eq!(res_success.status().as_u16(), 200);

  // Confirm server2 master.key file on disk was NOT replaced with server1's key! It keeps its own key!
  let server2_updated_key = std::fs::read(&server2_key_path).unwrap();
  assert_eq!(server2_updated_key, server2_original_key);
  assert_ne!(server2_updated_key, server1_key_bytes);

  // The client secret was re-keyed with everything else, and the link kept.
  let (sso_ciphertext, sso_nonce): (Vec<u8>, Vec<u8>) = sqlx::query_as(
    "SELECT client_secret_ciphertext, client_secret_nonce FROM sso_providers WHERE id='sso_backup'",
  )
  .fetch_one(state2.db.pool())
  .await
  .unwrap();
  assert_eq!(
    state2
      .crypto
      .decrypt_master(
        &sso_ciphertext,
        &sso_nonce,
        &app::services::crypto::sso_client_secret_aad("sso_backup"),
      )
      .unwrap()
      .as_slice(),
    b"sso-client-secret"
  );
  let linked: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM user_identities")
    .fetch_one(state2.db.pool())
    .await
    .unwrap();
  assert_eq!(linked, 1);

  // Sign in on server2 using restored admin account
  let (status, login, _) = call(
    &router2,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(
      json!({"email": "admin@dopbase.com", "password": "correct-horse-123", "sessionKind": "cli"}),
    ),
  )
  .await;
  assert_eq!(status, 200);
  let token2 = login["data"]["token"].as_str().unwrap();

  // Earlier versions are re-keyed too, so a rollback works on server2.
  let (status, rolled_back, _) = call(
    &router2,
    "POST",
    &format!("/api/v1/environments/{env_id}/secrets/DATABASE_URL/rollback"),
    Some(token2),
    Some(json!({"version": 1, "expectedVersion": 2})),
  )
  .await;
  assert_eq!(status, 200, "{rolled_back}");

  // Decrypt secret on server2 using server2's own re-keyed master key!
  let (status, secret_res, _) = call(
    &router2,
    "POST",
    &format!("/api/v1/environments/{env_id}/secrets/DATABASE_URL/reveal"),
    Some(token2),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(
    secret_res["data"]["value"],
    "postgres://prod:secret@db.internal:5432/main"
  );
}

#[tokio::test]
async fn test_download_master_key_cookie_session_without_csrf() {
  let (_dir, _state, router, _) = admin_setup().await;

  // Login as browser session
  let (status, _, headers) = call(
    &router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(json!({"email": "admin@dopbase.com", "password": "correct-horse-123", "sessionKind": "browser"})),
  )
  .await;
  assert_eq!(status, 200);

  let cookie = headers
    .get(header::SET_COOKIE)
    .and_then(|v| v.to_str().ok())
    .unwrap()
    .to_string();

  // Browser download of master key should NOT require X-Dopbase-CSRF header on GET
  let req = Request::builder()
    .method("GET")
    .uri("/api/v1/backups/master-key")
    .header(header::COOKIE, &cookie)
    .body(Body::empty())
    .unwrap();
  let res = router.clone().oneshot(req).await.unwrap();
  assert_eq!(res.status().as_u16(), 200);

  let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
    .await
    .unwrap();
  assert_eq!(body.len(), 32);
}

#[tokio::test]
async fn test_dashboard_upload_cross_key_rekeys_cleanly() {
  // Server 1 creates secret and backup
  let (dir1, _state1, router1, token1) = admin_setup().await;

  let (status, proj, _) = call(
    &router1,
    "POST",
    "/api/v1/projects",
    Some(&token1),
    Some(json!({"name": "shop-project"})),
  )
  .await;
  assert_eq!(status, 201);
  let project_id = proj["data"]["id"].as_str().unwrap();

  let (status, env, _) = call(
    &router1,
    "POST",
    &format!("/api/v1/projects/{project_id}/environments"),
    Some(&token1),
    Some(json!({"name": "production"})),
  )
  .await;
  assert_eq!(status, 201);
  let env_id = env["data"]["id"].as_str().unwrap();

  let (status, _, _) = call(
    &router1,
    "PUT",
    &format!("/api/v1/environments/{env_id}/secrets/API_KEY"),
    Some(&token1),
    Some(json!({"value": "super-secret-key-12345"})),
  )
  .await;
  assert_eq!(status, 200);

  let (status, backup_res, _) = call(
    &router1,
    "POST",
    "/api/v1/backups",
    Some(&token1),
    Some(json!({"name": "shop_backup"})),
  )
  .await;
  assert_eq!(status, 201);
  let backup_key = backup_res["data"]["key"].as_str().unwrap();

  let (status, raw_backup, _) = call_raw(
    &router1,
    "GET",
    &format!("/api/v1/backups/{backup_key}"),
    Some(&token1),
  )
  .await;
  assert_eq!(status, 200);

  let server1_key_bytes = std::fs::read(dir1.path().join("master.key")).unwrap();

  // Server 2 is an established server with its own key and admin
  let (dir2, _state2, router2, token2) = admin_setup().await;
  let server2_orig_key = std::fs::read(dir2.path().join("master.key")).unwrap();
  assert_ne!(server1_key_bytes, server2_orig_key);

  // Upload Server 1 backup with Server 1 master key to Server 2
  let boundary = "---------------------------987654321098765432109876543";
  let mut upload_body = Vec::new();
  upload_body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  upload_body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"shop_migrated.dop\"\r\n",
  );
  upload_body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  upload_body.extend_from_slice(&raw_backup);
  upload_body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  upload_body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"master_key\"; filename=\"master.key\"\r\n",
  );
  upload_body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  upload_body.extend_from_slice(&server1_key_bytes);
  upload_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

  let req_upload = Request::builder()
    .method("POST")
    .uri("/api/v1/backups/upload")
    .header(header::AUTHORIZATION, format!("Bearer {token2}"))
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(upload_body))
    .unwrap();
  let res_upload = router2.clone().oneshot(req_upload).await.unwrap();
  assert_eq!(res_upload.status().as_u16(), 201);
  let upload_res_body = axum::body::to_bytes(res_upload.into_body(), 1024 * 1024)
    .await
    .unwrap();
  let upload_json: Value = serde_json::from_slice(&upload_res_body).unwrap();
  let uploaded_key = upload_json["data"]["key"].as_str().unwrap();

  // Now restore on Server 2 directly WITHOUT any master key!
  // Because it was already re-keyed during upload to Server 2's master key!
  let (status, _, _) = call(
    &router2,
    "POST",
    &format!("/api/v1/backups/{uploaded_key}/restore"),
    Some(&token2),
    None,
  )
  .await;
  assert_eq!(status, 200);

  // Server 2 master key was NOT changed
  let server2_key_after = std::fs::read(dir2.path().join("master.key")).unwrap();
  assert_eq!(server2_key_after, server2_orig_key);

  // Reveal restored secret on Server 2
  let (status, secret_res, _) = call(
    &router2,
    "POST",
    &format!("/api/v1/environments/{env_id}/secrets/API_KEY/reveal"),
    Some(&token2),
    None,
  )
  .await;
  assert_eq!(status, 200);
  assert_eq!(secret_res["data"]["value"], "super-secret-key-12345");
}

#[tokio::test]
async fn restore_recovers_agent_and_expiring_runner_tokens() {
  let (_dir, state, router, token) = admin_setup().await;
  let now = Utc::now().to_rfc3339();
  sqlx::query("INSERT INTO accounts(id,kind,role_id,created_at,updated_at) VALUES(?,'agent','rol_ai_agent',?,?)")
    .bind("usr_backup_agent")
    .bind(&now)
    .bind(&now)
    .execute(state.db.pool())
    .await
    .unwrap();
  sqlx::query(
    "INSERT INTO agents(id,name,owner_id) VALUES(?,?,(SELECT id FROM accounts WHERE is_root=1))",
  )
  .bind("usr_backup_agent")
  .bind("backup-agent")
  .execute(state.db.pool())
  .await
  .unwrap();
  sqlx::query(
    "INSERT INTO personal_tokens(id,account_id,name,token_hash,scope,level,created_at,expires_at) VALUES(?,?,?,?,'all','metadata',?,?)",
  )
  .bind("ptk_backup_test")
  .bind("usr_backup_agent")
  .bind("restore-token")
  .bind(app::services::token::hash("dpp_restore_test"))
  .bind(&now)
  .bind(&now)
  .execute(state.db.pool())
  .await
  .unwrap();

  sqlx::query("INSERT INTO projects(id,name,created_at,updated_at) VALUES('prj_backup_test','backup-project',?,?)")
    .bind(&now).bind(&now).execute(state.db.pool()).await.unwrap();
  sqlx::query("INSERT INTO environments(id,project_id,name,created_at,updated_at) VALUES('env_backup_test','prj_backup_test','production',?,?)")
    .bind(&now).bind(&now).execute(state.db.pool()).await.unwrap();
  let runner_expiry = (Utc::now() + chrono::Duration::days(7)).to_rfc3339();
  sqlx::query("INSERT INTO runner_tokens(id,environment_id,name,token_hash,created_at,expires_at) VALUES('tok_backup_test','env_backup_test','restore-runner',?,?,?)")
    .bind(app::services::token::hash("dbs_restore_test"))
    .bind(&now).bind(&runner_expiry).execute(state.db.pool()).await.unwrap();

  let (status, backup, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({"name":"accounts_snapshot"})),
  )
  .await;
  assert_eq!(status, 201);
  let key = backup["data"]["key"].as_str().unwrap();

  sqlx::query("DELETE FROM personal_tokens")
    .execute(state.db.pool())
    .await
    .unwrap();
  sqlx::query("DELETE FROM runner_tokens")
    .execute(state.db.pool())
    .await
    .unwrap();
  sqlx::query("DELETE FROM accounts WHERE id='usr_backup_agent'")
    .execute(state.db.pool())
    .await
    .unwrap();

  let (status, _, _) = call(
    &router,
    "POST",
    &format!("/api/v1/backups/{key}/restore"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200);

  // The agent comes back with its owner, who is still this root.
  let owner: Option<String> =
    sqlx::query_scalar("SELECT owner_id FROM agents WHERE id='usr_backup_agent'")
      .fetch_one(state.db.pool())
      .await
      .unwrap();
  let root: String = sqlx::query_scalar("SELECT id FROM accounts WHERE is_root=1")
    .fetch_one(state.db.pool())
    .await
    .unwrap();
  let token_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM personal_tokens")
    .fetch_one(state.db.pool())
    .await
    .unwrap();
  assert_eq!(owner, Some(root));
  assert_eq!(token_count, 1);
  let restored_expiry: String =
    sqlx::query_scalar("SELECT expires_at FROM runner_tokens WHERE id='tok_backup_test'")
      .fetch_one(state.db.pool())
      .await
      .unwrap();
  assert_eq!(restored_expiry, runner_expiry);
}

#[test]
fn backup_keys_are_single_safe_path_components() {
  let directory = TempDir::new().unwrap();
  let backup_directory = directory.path().join("backups");

  for key in ["snapshot.dop", "release_2026-09-07.dop"] {
    let safe_key = sanitize_key(key).unwrap();
    let path = backup_directory.join(&safe_key);
    assert!(path.starts_with(&backup_directory));
    assert_eq!(path.parent(), Some(backup_directory.as_path()));
  }

  for key in [
    "../snapshot.dop",
    "/tmp/snapshot.dop",
    r"C:\temp\snapshot.dop",
    "nested/snapshot.dop",
    "snapshot..dop",
    ".dop",
    "snapshot.dop.exe",
    "snapshot%2fdanger.dop",
    "snapshot․report.dop",
  ] {
    assert!(
      sanitize_key(key).is_err(),
      "expected {key:?} to be rejected"
    );
  }
}

#[test]
fn backups_are_sealed_only_when_they_can_be_restored() {
  use app::modules::backups::snapshot::{MAX_BACKUP_FILE_BYTES, within_backup_limit};

  let limit = u64::try_from(MAX_BACKUP_FILE_BYTES).unwrap();
  assert!(within_backup_limit(0));
  assert!(within_backup_limit(limit));
  assert!(!within_backup_limit(limit + 1));
  assert!(!within_backup_limit(u64::MAX));
}

#[test]
fn backup_names_reject_path_syntax_and_deceptive_extensions() {
  for name in ["snapshot", "release_2026-09-07", "snapshot.dop"] {
    assert!(
      sanitize_name(name).is_ok(),
      "expected {name:?} to be accepted"
    );
  }

  for name in [
    "../snapshot",
    "/tmp/snapshot",
    r"C:\temp\snapshot",
    "nested/snapshot",
    "snapshot..dop",
    "snapshot.dop.exe",
    "snapshot․report",
  ] {
    assert!(
      sanitize_name(name).is_err(),
      "expected {name:?} to be rejected"
    );
  }
}

#[tokio::test]
async fn a_failed_rekey_names_no_environment_or_secret() {
  let (dir1, state1, router1, token1) = admin_setup().await;
  let (status, proj, _) = call(
    &router1,
    "POST",
    "/api/v1/projects",
    Some(&token1),
    Some(json!({"name": "shop-project"})),
  )
  .await;
  assert_eq!(status, 201);
  let project_id = proj["data"]["id"].as_str().unwrap();
  let (status, env, _) = call(
    &router1,
    "POST",
    &format!("/api/v1/projects/{project_id}/environments"),
    Some(&token1),
    Some(json!({"name": "production"})),
  )
  .await;
  assert_eq!(status, 201);
  let env_id = env["data"]["id"].as_str().unwrap();
  let (status, _, _) = call(
    &router1,
    "PUT",
    &format!("/api/v1/environments/{env_id}/secrets/STRIPE_KEY"),
    Some(&token1),
    Some(json!({"value": "sk-marker"})),
  )
  .await;
  assert_eq!(status, 200);
  // The archive still decrypts, but this row's data key can't be unwrapped.
  sqlx::query(
    "UPDATE secret_versions SET wrapped_key = zeroblob(48) WHERE wrapped_key IS NOT NULL",
  )
  .execute(state1.db.pool())
  .await
  .unwrap();
  let (status, backup_res, _) = call(
    &router1,
    "POST",
    "/api/v1/backups",
    Some(&token1),
    Some(json!({"name": "broken_backup"})),
  )
  .await;
  assert_eq!(status, 201);
  let backup_key = backup_res["data"]["key"].as_str().unwrap();
  let (status, raw_backup, _) = call_raw(
    &router1,
    "GET",
    &format!("/api/v1/backups/{backup_key}"),
    Some(&token1),
  )
  .await;
  assert_eq!(status, 200);
  let server1_key = std::fs::read(dir1.path().join("master.key")).unwrap();

  let (_dir2, _state2, router2, token2) = admin_setup().await;
  let boundary = "---------------------------111122223333444455556666777";
  let mut body = Vec::new();
  body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"file\"; filename=\"broken.dop\"\r\n",
  );
  body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body.extend_from_slice(&raw_backup);
  body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  body.extend_from_slice(
    b"Content-Disposition: form-data; name=\"master_key\"; filename=\"master.key\"\r\n",
  );
  body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body.extend_from_slice(&server1_key);
  body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
  let request = Request::builder()
    .method("POST")
    .uri("/api/v1/backups/upload")
    .header(header::AUTHORIZATION, format!("Bearer {token2}"))
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body))
    .unwrap();
  let response = router2.clone().oneshot(request).await.unwrap();
  assert_eq!(response.status().as_u16(), 400);
  let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
    .await
    .unwrap();
  let text = String::from_utf8_lossy(&bytes);
  let json: Value = serde_json::from_slice(&bytes).unwrap();
  assert_eq!(
    json["error"]["BACKUP_REKEY_FAILED"], "The backup could not be re-keyed with this master key.",
    "{text}"
  );
  assert!(!text.contains(env_id), "{text}");
  assert!(!text.contains("STRIPE_KEY"), "{text}");
}

/// Sends the start of a bootstrap restore over a real connection, promising
/// a 200 MB body but never sending more than `head`, and returns the status
/// line. A server that reads the whole upload before checking the setup
/// token never answers.
async fn partial_restore(
  router: axum::Router,
  extra_header: &str,
  head: &[u8],
) -> Option<String> {
  partial_post(router, "/api/v1/bootstrap/restore", extra_header, head).await
}

/// Sends the start of a 200 MB multipart upload to `path` and returns the
/// status line, or `None` when the server waits for the rest of the body.
async fn partial_post(
  router: axum::Router,
  path: &str,
  extra_header: &str,
  head: &[u8],
) -> Option<String> {
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
  let address = listener.local_addr().unwrap();
  tokio::spawn(async move {
    axum::serve(
      listener,
      router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .unwrap();
  });
  let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
  let request = format!(
    "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Type: multipart/form-data; boundary=XyZ\r\n{extra_header}Content-Length: 209715200\r\n\r\n"
  );
  stream.write_all(request.as_bytes()).await.unwrap();
  stream.write_all(head).await.unwrap();
  let mut reply = vec![0; 256];
  let read = tokio::time::timeout(std::time::Duration::from_secs(5), stream.read(&mut reply))
    .await
    .ok()?
    .ok()?;
  let text = String::from_utf8_lossy(&reply[..read]).into_owned();
  text.lines().next().map(str::to_owned)
}

// Security audit v1 H1: a caller without the setup token could make the
// server buffer a 250 MB upload before the token was checked.
#[tokio::test]
async fn bootstrap_restore_checks_the_setup_token_before_reading_the_file() {
  let directory = TempDir::new().unwrap();
  let config = ServerConfig {
    data_dir: directory.path().to_path_buf(),
    database_url: format!("sqlite://{}", directory.path().join("dopbase.db").display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: directory.path().join("master.key"),
    },
    features: app::services::features::Features::all(),
    ..ServerConfig::default()
  };
  let state = server::build_setup_state(config).await.unwrap();
  let router = server::router(state.clone());

  // A wrong token in the header is refused before any of the body.
  let status = partial_restore(
    router.clone(),
    "X-Dopbase-Setup-Token: dbs_wrong\r\n",
    b"--XyZ\r\n",
  )
  .await;
  assert_eq!(status.as_deref(), Some("HTTP/1.1 401 Unauthorized"));

  // A wrong token as the first form field is refused before the file.
  let head = b"--XyZ\r\nContent-Disposition: form-data; name=\"setup_token\"\r\n\r\ndbs_wrong\r\n--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"big.dop\"\r\n\r\nPK";
  let status = partial_restore(router.clone(), "", head).await;
  assert_eq!(status.as_deref(), Some("HTTP/1.1 401 Unauthorized"));

  // A file before any token is refused without reading it.
  let head =
    b"--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"big.dop\"\r\n\r\nPK";
  let status = partial_restore(router.clone(), "", head).await;
  assert_eq!(status.as_deref(), Some("HTTP/1.1 400 Bad Request"));

  // So is a master key before any token.
  let head = b"--XyZ\r\nContent-Disposition: form-data; name=\"master_key\"; filename=\"master.key\"\r\n\r\nAA";
  let status = partial_restore(router.clone(), "", head).await;
  assert_eq!(status.as_deref(), Some("HTTP/1.1 400 Bad Request"));

  // A setup token field that never ends is refused once it's too long to
  // be one, not read to the end of the upload.
  let mut head = b"--XyZ\r\nContent-Disposition: form-data; name=\"setup_token\"\r\n\r\n".to_vec();
  head.extend(std::iter::repeat_n(b'a', 64 * 1024));
  let status = partial_restore(router, "", &head).await;
  assert_eq!(status.as_deref(), Some("HTTP/1.1 400 Bad Request"));
  state.db.close().await;
}

#[path = "support/permissions.rs"]
mod permissions;

#[path = "modules/bootstrap/restore.rs"]
mod bootstrap_restore;

#[path = "modules/backups/crafted.rs"]
mod crafted;

#[path = "modules/backups/refusals.rs"]
mod refusals;

#[path = "modules/backups/v020_backup_roundtrip.rs"]
mod v020_backup_roundtrip;

#[path = "modules/backups/v020_upgrade_restore.rs"]
mod v020_upgrade_restore;

// Security audit N5: a CLI token reached the master key and restore with no
// fresh sign-in, so a token leaked from a laptop was enough.
#[tokio::test]
async fn the_master_key_and_restore_need_a_recent_sign_in_from_the_cli_too() {
  let (_dir, state, router, token) = admin_setup().await;
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({"name":"recent"})),
  )
  .await;
  assert_eq!(status, 201);
  sqlx::query("UPDATE sessions SET recent_auth_at = $1 WHERE kind = 'cli'")
    .bind(
      (Utc::now() - state.config.reauth_interval().unwrap() - chrono::Duration::minutes(1))
        .to_rfc3339(),
    )
    .execute(state.db.pool())
    .await
    .unwrap();
  let (status, _, _) = call_raw(&router, "GET", "/api/v1/backups/master-key", Some(&token)).await;
  assert_eq!(status, 403);
  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/backups/recent.dop/restore",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 403, "{body}");
  assert!(body["error"]["RECENT_AUTHENTICATION_REQUIRED"].is_string());

  // Confirming the password from the CLI opens both again.
  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/auth/reauthenticate",
    Some(&token),
    Some(json!({"password":"correct-horse-123"})),
  )
  .await;
  assert_eq!(status, 200, "{body}");
  let (status, _, _) = call_raw(&router, "GET", "/api/v1/backups/master-key", Some(&token)).await;
  assert_eq!(status, 200);
  state.db.close().await;
}

/// A member with no backup role, signed in from the CLI.
async fn member_token(router: &Router) -> String {
  // People are added from the Admin UI, so this takes a browser session.
  let (status, login, headers) = call(
    router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(
      json!({"email":"admin@dopbase.com","password":"correct-horse-123","sessionKind":"browser"}),
    ),
  )
  .await;
  assert_eq!(status, 200, "{login}");
  let cookie = headers
    .get(header::SET_COOKIE)
    .unwrap()
    .to_str()
    .unwrap()
    .split(';')
    .next()
    .unwrap()
    .to_owned();
  let csrf = login["data"]["csrfToken"].as_str().unwrap();
  let request = Request::builder()
    .method("POST")
    .uri("/api/v1/users")
    .header(header::COOKIE, cookie)
    .header("X-Dopbase-CSRF", csrf)
    .header(header::CONTENT_TYPE, "application/json")
    .body(Body::from(
      json!({"email":"member@dopbase.com","password":"correct-horse-456","role":"member"})
        .to_string(),
    ))
    .unwrap();
  let response = router.clone().oneshot(request).await.unwrap();
  assert_eq!(response.status().as_u16(), 201);
  let (status, login, _) = call(
    router,
    "POST",
    "/api/v1/auth/login",
    None,
    Some(json!({"email":"member@dopbase.com","password":"correct-horse-456","sessionKind":"cli"})),
  )
  .await;
  assert_eq!(status, 200, "{login}");
  login["data"]["token"].as_str().unwrap().to_owned()
}

// Production review, must fix 4: any signed-in account could make the
// server read a 250 MB upload before it checked who may upload.
#[tokio::test]
async fn backup_upload_checks_the_role_before_reading_the_file() {
  let (_dir, state, router, _) = admin_setup().await;
  let member = member_token(&router).await;
  let head =
    b"--XyZ\r\nContent-Disposition: form-data; name=\"file\"; filename=\"big.dop\"\r\n\r\nPK";
  let status = partial_post(
    router.clone(),
    "/api/v1/backups/upload",
    &format!("Authorization: Bearer {member}\r\n"),
    head,
  )
  .await;
  assert_eq!(status.as_deref(), Some("HTTP/1.1 403 Forbidden"));
  state.db.close().await;
}

// The 250 MB limit belongs to the upload alone. The other backup routes
// take a name or a key and keep the server-wide 3 MB limit.
#[tokio::test]
async fn only_the_backup_upload_takes_a_large_body() {
  let (_dir, state, router, token) = admin_setup().await;
  let large_name = "a".repeat(4 * 1024 * 1024);
  let (status, _, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({"name": large_name})),
  )
  .await;
  assert_eq!(status, 413);

  // A 4 MB upload gets past the body limit and fails as a bad backup.
  let boundary = "XyZ";
  let mut body = Vec::new();
  body.extend_from_slice(
    format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"junk.dop\"\r\nContent-Type: application/octet-stream\r\n\r\n").as_bytes(),
  );
  body.extend(std::iter::repeat_n(0x5a_u8, 4 * 1024 * 1024));
  body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
  let request = Request::builder()
    .method("POST")
    .uri("/api/v1/backups/upload")
    .header(header::AUTHORIZATION, format!("Bearer {token}"))
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body))
    .unwrap();
  let response = router.clone().oneshot(request).await.unwrap();
  assert_eq!(response.status().as_u16(), 400);
  state.db.close().await;
}

/// Sends a setup restore of `file` named `file_name` with `setup_token`.
async fn setup_restore(
  router: &Router,
  setup_token: &str,
  file_name: &str,
  file: &[u8],
) -> (u16, Value) {
  let boundary = "dopbase-test-boundary";
  let mut body = Vec::new();
  body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
  body.extend_from_slice(b"Content-Disposition: form-data; name=\"setup_token\"\r\n\r\n");
  body.extend_from_slice(setup_token.as_bytes());
  body.extend_from_slice(format!("\r\n--{boundary}\r\n").as_bytes());
  body.extend_from_slice(
    format!("Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\n")
      .as_bytes(),
  );
  body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
  body.extend_from_slice(file);
  body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
  let request = Request::builder()
    .method("POST")
    .uri("/api/v1/bootstrap/restore")
    .header(
      header::CONTENT_TYPE,
      format!("multipart/form-data; boundary={boundary}"),
    )
    .body(Body::from(body))
    .unwrap();
  let response = router.clone().oneshot(request).await.unwrap();
  let status = response.status().as_u16();
  let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
  (
    status,
    serde_json::from_slice(&bytes).unwrap_or(Value::Null),
  )
}

fn backup_files(dir: &std::path::Path) -> Vec<String> {
  let mut names: Vec<String> = std::fs::read_dir(dir.join("backups"))
    .map(|entries| {
      entries
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
    })
    .unwrap_or_default();
  names.sort();
  names
}

#[tokio::test]
async fn a_failed_setup_restore_can_be_retried_with_the_same_file() {
  let (source_dir, _source, source_router, token) = admin_setup().await;
  let (_, created, _) = call(
    &source_router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({ "name": "seed" })),
  )
  .await;
  let key = created["data"]["key"].as_str().unwrap();
  let (status, file, _) = call_raw(
    &source_router,
    "GET",
    &format!("/api/v1/backups/{key}"),
    Some(&token),
  )
  .await;
  assert_eq!(status, 200);

  let dir = TempDir::new().unwrap();
  let config = ServerConfig {
    data_dir: dir.path().to_path_buf(),
    database_url: format!("sqlite://{}", dir.path().join("dopbase.db").display()),
    master_key: app::config::MasterKeyConfig {
      provider: "file".into(),
      path: source_dir.path().join("master.key"),
    },
    features: app::services::features::Features::all(),
    ..ServerConfig::default()
  };
  let state = server::build_setup_state(config).await.unwrap();
  let router = server::router(state.clone());
  let setup_token = state.setup.read().await.token.clone().unwrap();

  // A missing live table makes the restore fail after its copy is saved.
  // It has to be one the restore writes into by its `main.` name: with the
  // backup attached, an unqualified name would find the backup's table.
  sqlx::query("ALTER TABLE groups RENAME TO groups_away")
    .execute(state.db.pool())
    .await
    .unwrap();
  let (status, body) = setup_restore(&router, &setup_token, "seed.dop", &file).await;
  assert_eq!(status, 500, "{body}");
  assert!(backup_files(dir.path()).is_empty());
  sqlx::query("ALTER TABLE groups_away RENAME TO groups")
    .execute(state.db.pool())
    .await
    .unwrap();

  // The retry runs, and its copy steps around a backup of the same name.
  std::fs::write(dir.path().join("backups").join("seed.dop"), b"older").unwrap();
  let (status, body) = setup_restore(&router, &setup_token, "seed.dop", &file).await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"]["key"], "seed_1.dop");
  assert_eq!(backup_files(dir.path()), ["seed.dop", "seed_1.dop"]);
  let recorded: i64 = sqlx::query_scalar(
    "SELECT COUNT(*) FROM audit_events WHERE action = 'backup.restored_bootstrap' AND resource_id = 'seed_1.dop'",
  )
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  assert_eq!(recorded, 1);
  state.db.close().await;
}

#[tokio::test]
async fn deleting_a_backup_that_cannot_be_recorded_keeps_the_file() {
  let (dir, state, router, token) = admin_setup().await;
  let (_, created, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({ "name": "keep_me" })),
  )
  .await;
  let key = created["data"]["key"].as_str().unwrap().to_owned();
  let path = format!("/api/v1/backups/{key}");

  sqlx::query("ALTER TABLE audit_events RENAME TO audit_events_away")
    .execute(state.db.pool())
    .await
    .unwrap();
  let (status, body, _) = call(&router, "DELETE", &path, Some(&token), None).await;
  assert_eq!(status, 500, "{body}");
  assert!(dir.path().join("backups").join(&key).exists());
  sqlx::query("ALTER TABLE audit_events_away RENAME TO audit_events")
    .execute(state.db.pool())
    .await
    .unwrap();

  let (status, body, _) = call(&router, "DELETE", &path, Some(&token), None).await;
  assert_eq!(status, 200, "{body}");
  assert!(!dir.path().join("backups").join(&key).exists());
  let recorded: i64 = sqlx::query_scalar(
    "SELECT COUNT(*) FROM audit_events WHERE action = 'backup.deleted' AND resource_id = $1",
  )
  .bind(&key)
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  assert_eq!(recorded, 1);
  state.db.close().await;
}
