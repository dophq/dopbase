//! Backup requests that are refused, and what each one leaves behind.

use super::*;

/// One multipart part: field name, optional file name, bytes.
pub(super) type Part<'a> = (&'a str, Option<&'a str>, &'a [u8]);

pub(super) async fn upload(
  router: &Router,
  token: &str,
  parts: &[Part<'_>],
) -> (u16, Value) {
  let boundary = "dopbase-upload-boundary";
  let mut body = Vec::new();
  for (name, file_name, bytes) in parts {
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    let disposition = match file_name {
      Some(file_name) => {
        format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{file_name}\"\r\n")
      }
      None => format!("Content-Disposition: form-data; name=\"{name}\"\r\n"),
    };
    body.extend_from_slice(disposition.as_bytes());
    body.extend_from_slice(b"Content-Type: application/octet-stream\r\n\r\n");
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n");
  }
  body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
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
  let status = response.status().as_u16();
  let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
  (
    status,
    serde_json::from_slice(&bytes).unwrap_or(Value::Null),
  )
}

/// Makes a backup named `name` and returns its file.
pub(super) async fn backup_bytes(
  router: &Router,
  token: &str,
  name: &str,
) -> Vec<u8> {
  let (status, body, _) = call(
    router,
    "POST",
    "/api/v1/backups",
    Some(token),
    Some(json!({ "name": name })),
  )
  .await;
  assert_eq!(status, 201, "{body}");
  let (status, bytes, _) = call_raw(
    router,
    "GET",
    &format!("/api/v1/backups/{name}.dop"),
    Some(token),
  )
  .await;
  assert_eq!(status, 200);
  bytes
}

/// A backup made by another server, so sealed with another master key.
async fn foreign_backup() -> Vec<u8> {
  let (_dir, state, router, token) = admin_setup().await;
  let bytes = backup_bytes(&router, &token, "elsewhere").await;
  state.db.close().await;
  bytes
}

fn error_code(body: &Value) -> String {
  body["error"]
    .as_object()
    .and_then(|errors| errors.keys().next().cloned())
    .unwrap_or_default()
}

async fn audit_count(
  state: &app::state::AppState,
  action: &str,
) -> i64 {
  sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE action = $1")
    .bind(action)
    .fetch_one(state.db.pool())
    .await
    .unwrap()
}

#[tokio::test]
async fn a_missing_backup_is_not_found_by_download_restore_or_delete() {
  let (_dir, state, router, token) = admin_setup().await;

  for (method, path) in [
    ("GET", "/api/v1/backups/missing.dop"),
    ("POST", "/api/v1/backups/missing.dop/restore"),
    ("DELETE", "/api/v1/backups/missing.dop"),
  ] {
    let (status, body, _) = call(&router, method, path, Some(&token), None).await;
    assert_eq!(status, 404, "{method} {path}: {body}");
    assert_eq!(error_code(&body), "BACKUP_NOT_FOUND", "{method} {path}");
  }
  state.db.close().await;
}

#[tokio::test]
async fn a_backup_name_already_in_use_is_refused_and_the_first_backup_kept() {
  let (dir, state, router, token) = admin_setup().await;
  let first = backup_bytes(&router, &token, "nightly").await;

  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({ "name": "nightly" })),
  )
  .await;

  assert_eq!(status, 409, "{body}");
  assert_eq!(error_code(&body), "BACKUP_EXISTS");
  assert_eq!(
    std::fs::read(dir.path().join("backups/nightly.dop")).unwrap(),
    first
  );
  state.db.close().await;
}

#[tokio::test]
async fn a_backup_that_cannot_be_recorded_leaves_no_file() {
  let (dir, state, router, token) = admin_setup().await;
  sqlx::query("ALTER TABLE audit_events RENAME TO audit_events_away")
    .execute(state.db.pool())
    .await
    .unwrap();

  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({ "name": "unrecorded" })),
  )
  .await;

  assert_eq!(status, 500, "{body}");
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_that_cannot_be_recorded_leaves_no_file() {
  let (dir, state, router, token) = admin_setup().await;
  let bytes = backup_bytes(&router, &token, "source").await;
  std::fs::remove_file(dir.path().join("backups/source.dop")).unwrap();
  sqlx::query("ALTER TABLE audit_events RENAME TO audit_events_away")
    .execute(state.db.pool())
    .await
    .unwrap();

  let (status, body) = upload(&router, &token, &[("file", Some("copy.dop"), &bytes)]).await;

  assert_eq!(status, 500, "{body}");
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_without_a_file_part_is_refused() {
  let (dir, state, router, token) = admin_setup().await;

  let (status, body) = upload(&router, &token, &[("note", None, b"hello")]).await;

  assert_eq!(status, 400, "{body}");
  assert_eq!(error_code(&body), "BACKUP_FILE_MISSING");
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_skips_parts_it_does_not_know() {
  let (dir, state, router, token) = admin_setup().await;
  let bytes = backup_bytes(&router, &token, "source").await;

  let (status, body) = upload(
    &router,
    &token,
    &[
      ("comment", None, b"made before the upgrade"),
      ("file", Some("copy.dop"), &bytes),
    ],
  )
  .await;

  assert_eq!(status, 201, "{body}");
  assert_eq!(body["data"]["key"], "copy.dop");
  assert_eq!(backup_files(dir.path()), ["copy.dop", "source.dop"]);
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_with_an_empty_key_part_opens_with_this_server_s_key() {
  let (dir, state, router, token) = admin_setup().await;
  let bytes = backup_bytes(&router, &token, "source").await;

  let (status, body) = upload(
    &router,
    &token,
    &[("key", None, b""), ("file", Some("copy.dop"), &bytes)],
  )
  .await;

  assert_eq!(status, 201, "{body}");
  assert_eq!(
    std::fs::read(dir.path().join("backups/copy.dop")).unwrap(),
    bytes
  );
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_with_an_unusable_file_name_gets_a_generated_one() {
  let (dir, state, router, token) = admin_setup().await;
  let bytes = backup_bytes(&router, &token, "source").await;

  let (status, body) = upload(&router, &token, &[("file", Some("..dop"), &bytes)]).await;

  assert_eq!(status, 201, "{body}");
  let key = body["data"]["key"].as_str().unwrap();
  assert!(
    key.starts_with("uploaded_backup_") && key.ends_with(".dop"),
    "{key}"
  );
  assert!(dir.path().join("backups").join(key).is_file());
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_with_a_malformed_master_key_is_refused() {
  let (dir, state, router, token) = admin_setup().await;
  let bytes = foreign_backup().await;

  let (status, body) = upload(
    &router,
    &token,
    &[
      ("key", None, b"not-a-key"),
      ("file", Some("copy.dop"), &bytes),
    ],
  )
  .await;

  assert_eq!(status, 400, "{body}");
  assert_eq!(error_code(&body), "INVALID_MASTER_KEY");
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

#[tokio::test]
async fn an_upload_with_the_wrong_master_key_is_refused() {
  let (dir, state, router, token) = admin_setup().await;
  let bytes = foreign_backup().await;
  let wrong = "ab".repeat(32);

  let (status, body) = upload(
    &router,
    &token,
    &[
      ("master_key", None, wrong.as_bytes()),
      ("file", Some("copy.dop"), &bytes),
    ],
  )
  .await;

  assert_eq!(status, 400, "{body}");
  assert_eq!(error_code(&body), "BACKUP_INVALID");
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

/// Puts a backup made by another server into this server's backup folder.
async fn foreign_backup_on_disk(dir: &std::path::Path) {
  let bytes = foreign_backup().await;
  std::fs::create_dir_all(dir.join("backups")).unwrap();
  std::fs::write(dir.join("backups/elsewhere.dop"), bytes).unwrap();
}

#[tokio::test]
async fn a_restore_tells_a_missing_master_key_from_a_wrong_one() {
  let (dir, state, router, token) = admin_setup().await;
  foreign_backup_on_disk(dir.path()).await;
  let restore = |body: Option<Value>| {
    call(
      &router,
      "POST",
      "/api/v1/backups/elsewhere.dop/restore",
      Some(&token),
      body,
    )
  };

  let (status, missing, _) = restore(None).await;
  assert_eq!(status, 400, "{missing}");
  let (status, wrong, _) = restore(Some(json!({ "master_key": "cd".repeat(32) }))).await;
  assert_eq!(status, 400, "{wrong}");

  let message = |body: &Value| {
    body["error"]["BACKUP_DECRYPT_FAILED"]
      .as_str()
      .unwrap_or_else(|| panic!("{body}"))
      .to_owned()
  };
  assert!(
    message(&missing).contains("Ensure you provided"),
    "{missing}"
  );
  assert!(
    message(&wrong).contains("with the provided master key"),
    "{wrong}"
  );
  assert_eq!(audit_count(&state, "backup.restored").await, 0);
  state.db.close().await;
}

#[tokio::test]
async fn a_restore_with_a_malformed_master_key_is_refused() {
  let (dir, state, router, token) = admin_setup().await;
  foreign_backup_on_disk(dir.path()).await;

  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/backups/elsewhere.dop/restore",
    Some(&token),
    Some(json!({ "master_key": "too-short" })),
  )
  .await;

  assert_eq!(status, 400, "{body}");
  assert_eq!(error_code(&body), "INVALID_MASTER_KEY");
  state.db.close().await;
}

#[tokio::test]
async fn only_backup_managers_may_download_the_master_key() {
  let (_dir, state, router, _) = admin_setup().await;
  let member = member_token(&router).await;

  let (status, bytes, _) =
    call_raw(&router, "GET", "/api/v1/backups/master-key", Some(&member)).await;

  assert_eq!(status, 403);
  assert_ne!(bytes.len(), 32);
  assert_eq!(audit_count(&state, "master_key.downloaded").await, 0);
  state.db.close().await;
}

#[tokio::test]
async fn files_in_the_backup_folder_with_unsafe_names_are_not_listed() {
  let (dir, state, router, token) = admin_setup().await;
  backup_bytes(&router, &token, "listed").await;
  let backups = dir.path().join("backups");
  std::fs::write(backups.join("has space.dop"), b"x").unwrap();
  std::fs::write(backups.join("notes.txt"), b"x").unwrap();

  let (status, body, _) = call(&router, "GET", "/api/v1/backups", Some(&token), None).await;

  assert_eq!(status, 200, "{body}");
  let keys: Vec<&str> = body["data"]
    .as_array()
    .unwrap()
    .iter()
    .map(|item| item["key"].as_str().unwrap())
    .collect();
  assert_eq!(keys, ["listed.dop"]);
  state.db.close().await;
}

#[tokio::test]
async fn a_cut_off_upload_is_refused() {
  let (dir, state, router, token) = admin_setup().await;
  let body =
    b"--cut\r\nContent-Disposition: form-data; name=\"file\"; filename=\"copy.dop\"\r\n\r\nPK"
      .to_vec();
  let request = Request::builder()
    .method("POST")
    .uri("/api/v1/backups/upload")
    .header(header::AUTHORIZATION, format!("Bearer {token}"))
    .header(header::CONTENT_TYPE, "multipart/form-data; boundary=cut")
    .body(Body::from(body))
    .unwrap();

  let response = router.clone().oneshot(request).await.unwrap();

  assert_eq!(response.status().as_u16(), 400);
  let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
  let body: Value = serde_json::from_slice(&bytes).unwrap();
  assert_eq!(error_code(&body), "MULTIPART_ERROR");
  // The file part itself was cut, not the form around it.
  let message = body["error"]["MULTIPART_ERROR"].as_str().unwrap();
  assert!(message.contains("uploaded file data"), "{message}");
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

/// Sets the backup folder's mode. With 0o500 no file in it can be added or
/// removed; 0o700 undoes that so the temp dir can be cleaned up.
#[cfg(unix)]
fn set_backup_folder_mode(
  dir: &std::path::Path,
  mode: u32,
) {
  use std::os::unix::fs::PermissionsExt;
  let backups = dir.join("backups");
  std::fs::create_dir_all(&backups).unwrap();
  std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(mode)).unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn a_backup_that_cannot_be_written_is_not_recorded() {
  if !crate::permissions::enforced() {
    return;
  }
  let (dir, state, router, token) = admin_setup().await;
  set_backup_folder_mode(dir.path(), 0o500);

  let (status, body, _) = call(
    &router,
    "POST",
    "/api/v1/backups",
    Some(&token),
    Some(json!({ "name": "unwritable" })),
  )
  .await;

  set_backup_folder_mode(dir.path(), 0o700);
  assert_eq!(status, 500, "{body}");
  assert_eq!(audit_count(&state, "backup.created").await, 0);
  assert!(backup_files(dir.path()).is_empty());
  state.db.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn a_backup_that_cannot_be_removed_is_kept_and_its_deletion_not_recorded() {
  if !crate::permissions::enforced() {
    return;
  }
  let (dir, state, router, token) = admin_setup().await;
  backup_bytes(&router, &token, "stuck").await;
  set_backup_folder_mode(dir.path(), 0o500);

  let (status, body, _) = call(
    &router,
    "DELETE",
    "/api/v1/backups/stuck.dop",
    Some(&token),
    None,
  )
  .await;

  set_backup_folder_mode(dir.path(), 0o700);
  assert_eq!(status, 500, "{body}");
  assert_eq!(audit_count(&state, "backup.deleted").await, 0);
  assert_eq!(backup_files(dir.path()), ["stuck.dop"]);
  state.db.close().await;
}
