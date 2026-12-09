use super::*;

fn item(
  environment_id: &str,
  key: &str,
) -> String {
  format!("/api/v1/environments/{environment_id}/secrets/{key}")
}

async fn put(
  router: &Router,
  token: &str,
  environment_id: &str,
  key: &str,
  body: Value,
) -> (u16, Value) {
  let (status, body, _) = call(
    router,
    "PUT",
    &item(environment_id, key),
    Some(token),
    Some(body),
  )
  .await;
  (status, body)
}

async fn revealed(
  router: &Router,
  token: &str,
  environment_id: &str,
  key: &str,
) -> String {
  let (status, body, _) = call(
    router,
    "POST",
    &format!("{}/reveal", item(environment_id, key)),
    Some(token),
    Some(json!({})),
  )
  .await;
  assert_eq!(status, 200, "{body}");
  body["data"]["value"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn a_generated_value_is_stored_but_never_sent_back() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  let (status, body) = put(
    &router,
    &token,
    &id,
    "SESSION_SECRET",
    json!({"generate":{"format":"hex","bytes":32}}),
  )
  .await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"]["version"], 1);
  let value = revealed(&router, &token, &id, "SESSION_SECRET").await;
  assert_eq!(hex::decode(&value).unwrap().len(), 32);
  assert!(!body.to_string().contains(&value), "{body}");
}

#[tokio::test]
async fn generate_without_bytes_makes_a_32_byte_value() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  let (status, body) = put(
    &router,
    &token,
    &id,
    "TOKEN",
    json!({"generate":{"format":"base62"}}),
  )
  .await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(revealed(&router, &token, &id, "TOKEN").await.len(), 43);
}

#[tokio::test]
async fn generating_over_an_existing_key_stores_a_new_version() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  put(
    &router,
    &token,
    &id,
    "TOKEN",
    json!({"value":"typed-value"}),
  )
  .await;
  let (status, body) = put(
    &router,
    &token,
    &id,
    "TOKEN",
    json!({"generate":{"format":"base64url"}}),
  )
  .await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"]["version"], 2);
  assert_ne!(revealed(&router, &token, &id, "TOKEN").await, "typed-value");
}

#[tokio::test]
async fn the_audit_event_says_how_the_value_was_made_without_the_value() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  put(
    &router,
    &token,
    &id,
    "AES_KEY",
    json!({"generate":{"format":"base64","bytes":16}}),
  )
  .await;
  let value = revealed(&router, &token, &id, "AES_KEY").await;
  let (status, body, _) = call(
    &router,
    "GET",
    "/api/v1/audit-events?action=secret.created",
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200, "{body}");
  let events = body["data"]["items"].as_array().unwrap();
  let event = events
    .iter()
    .find(|event| event["metadata"]["key"] == "AES_KEY")
    .unwrap();
  assert_eq!(
    event["metadata"]["generated"],
    json!({"format":"base64","bytes":16})
  );
  assert!(!body.to_string().contains(&value), "{body}");
}

#[tokio::test]
async fn a_bad_generate_request_is_refused_and_writes_nothing() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  for (key, request) in [
    ("TOO_SMALL", json!({"generate":{"format":"hex","bytes":15}})),
    (
      "TOO_LARGE",
      json!({"generate":{"format":"hex","bytes":1025}}),
    ),
    ("BOTH", json!({"value":"typed","generate":{"format":"hex"}})),
    ("NEITHER", json!({})),
    (
      "AS_FILE",
      json!({"generate":{"format":"hex"},"file":{"name":"key.pem","encoding":"text"}}),
    ),
  ] {
    let (status, body) = put(&router, &token, &id, key, request).await;
    assert_eq!(status, 422, "{key}: {body}");
    assert!(
      body["error"]["SECRET_GENERATE_INVALID"].is_string(),
      "{key}: {body}"
    );
  }
  let (status, body, _) = call(
    &router,
    "GET",
    &format!("/api/v1/environments/{id}/secrets"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"], json!([]), "{body}");
}

#[tokio::test]
async fn a_malformed_generate_request_is_a_422_and_writes_nothing() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  for (key, request) in [
    ("UNKNOWN_FORMAT", json!({"generate":{"format":"base32"}})),
    (
      "MISSPELLED_BYTES",
      json!({"generate":{"format":"hex","length":64}}),
    ),
    (
      "TEXT_BYTES",
      json!({"generate":{"format":"hex","bytes":"64"}}),
    ),
  ] {
    let (status, body) = put(&router, &token, &id, key, request).await;
    assert_eq!(status, 422, "{key}: {body}");
  }
  let (status, body, _) = call(
    &router,
    "GET",
    &format!("/api/v1/environments/{id}/secrets"),
    Some(&token),
    None,
  )
  .await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"], json!([]), "{body}");
}

#[tokio::test]
async fn the_largest_size_is_accepted() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  let (status, body) = put(
    &router,
    &token,
    &id,
    "LARGE",
    json!({"generate":{"format":"hex","bytes":1024}}),
  )
  .await;
  assert_eq!(status, 200, "{body}");
  let value = revealed(&router, &token, &id, "LARGE").await;
  assert_eq!(hex::decode(&value).unwrap().len(), 1024);
}

#[tokio::test]
async fn create_only_keeps_an_existing_value_when_generating() {
  let (_dir, _state, router, token, id) = admin_environment().await;
  put(&router, &token, &id, "TOKEN", json!({"value":"kept-value"})).await;
  let (status, body) = put(
    &router,
    &token,
    &id,
    "TOKEN",
    json!({"generate":{"format":"hex"},"createOnly":true}),
  )
  .await;
  assert_eq!(status, 409, "{body}");
  assert_eq!(revealed(&router, &token, &id, "TOKEN").await, "kept-value");
}
