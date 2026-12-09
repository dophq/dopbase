//! The export and reveal routes and secret references: stored text unless
//! asked.

use super::grants_access::{instance, send};
use super::*;

async fn export(
  router: &Router,
  token: &str,
  environment_id: &str,
  query: &str,
) -> std::collections::BTreeMap<String, String> {
  let (status, body) = send(
    router,
    "POST",
    &format!("/api/v1/environments/{environment_id}/secrets/export{query}"),
    super::grants_access::As::Token(token),
    None,
  )
  .await;
  assert_eq!(status, 200, "{query}: {body}");
  body["data"]["entries"]
    .as_array()
    .unwrap()
    .iter()
    .map(|entry| {
      (
        entry["key"].as_str().unwrap().to_owned(),
        entry["value"].as_str().unwrap().to_owned(),
      )
    })
    .collect()
}

#[tokio::test]
async fn export_resolves_references_only_when_asked_and_only_while_on() {
  let (_dir, state, router) = test_app().await;
  let (root, env) = instance(&state, &router).await;
  let dev = &env["payments/dev"];
  for (key, value) in [("DB_USER", "app"), ("DB_URL", "pgsql://${DB_USER}@db")] {
    let (status, body) = send(
      &router,
      "PUT",
      &format!("/api/v1/environments/{dev}/secrets/{key}"),
      root.cli(),
      Some(json!({ "value": value })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
  }
  let (status, body) = send(
    &router,
    "POST",
    &format!("/api/v1/environments/{dev}/tokens"),
    root.cli(),
    Some(json!({"name":"deploy","role":"runner"})),
  )
  .await;
  assert_eq!(status, 201, "{body}");
  let token = body["data"]["plaintextToken"].as_str().unwrap().to_owned();

  // Stored text by default, which the `.env` editor, `environment edit`
  // and `clone` save back.
  assert_eq!(
    export(&router, &token, dev, "").await["DB_URL"],
    "pgsql://${DB_USER}@db"
  );
  assert_eq!(
    export(&router, &token, dev, "?files=exclude").await["DB_URL"],
    "pgsql://${DB_USER}@db"
  );
  // Final values when asked.
  assert_eq!(
    export(&router, &token, dev, "?references=resolve").await["DB_URL"],
    "pgsql://app@db"
  );
  assert_eq!(
    export(&router, &token, dev, "?files=exclude&references=resolve").await["DB_URL"],
    "pgsql://app@db"
  );
  // With the flag off, asking changes nothing.
  let off = with_features(
    &state,
    app::services::features::Features {
      secret_references: false,
      ..app::services::features::Features::all()
    },
  );
  assert_eq!(
    export(&off, &token, dev, "?references=resolve").await["DB_URL"],
    "pgsql://${DB_USER}@db"
  );
  // An unknown value is refused, like any bad query.
  let (status, _) = send(
    &router,
    "POST",
    &format!("/api/v1/environments/{dev}/secrets/export?references=yes"),
    super::grants_access::As::Token(&token),
    None,
  )
  .await;
  assert_eq!(status, 400);
}

#[tokio::test]
async fn export_keys_sends_and_audits_only_those_keys() {
  let (_dir, state, router) = test_app().await;
  let (root, env) = instance(&state, &router).await;
  let dev = &env["payments/dev"];
  for (key, value) in [
    ("DB_USER", "app"),
    ("DB_URL", "pgsql://${DB_USER}@db"),
    ("API_KEY", "left-out"),
  ] {
    let (status, body) = send(
      &router,
      "PUT",
      &format!("/api/v1/environments/{dev}/secrets/{key}"),
      root.cli(),
      Some(json!({ "value": value })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
  }
  let (status, body) = send(
    &router,
    "POST",
    &format!("/api/v1/environments/{dev}/tokens"),
    root.cli(),
    Some(json!({"name":"deploy","role":"runner"})),
  )
  .await;
  assert_eq!(status, 201, "{body}");
  let token = body["data"]["plaintextToken"].as_str().unwrap().to_owned();

  // References still read the keys left out, and a key that isn't stored
  // is simply absent.
  let exported = export(&router, &token, dev, "?keys=DB_URL,NOPE&references=resolve").await;
  assert_eq!(
    exported,
    std::collections::BTreeMap::from([("DB_URL".to_owned(), "pgsql://app@db".to_owned())])
  );
  assert_eq!(
    export(&router, &token, dev, "?keys=API_KEY").await,
    std::collections::BTreeMap::from([("API_KEY".to_owned(), "left-out".to_owned())])
  );
  let audited: String = sqlx::query_scalar(
    "SELECT json(metadata) FROM audit_events WHERE action='secret.exported' ORDER BY seq DESC LIMIT 1",
  )
  .fetch_one(state.db.pool())
  .await
  .unwrap();
  let audited: Value = serde_json::from_str(&audited).unwrap();
  assert_eq!(audited["count"], 1);
  assert_eq!(audited["keys"], json!(["API_KEY"]));

  let (status, _) = send(
    &router,
    "POST",
    &format!("/api/v1/environments/{dev}/secrets/export?keys=,"),
    super::grants_access::As::Token(&token),
    None,
  )
  .await;
  assert_eq!(status, 400);
}

async fn reveal(
  router: &Router,
  token: &str,
  environment_id: &str,
  query: &str,
) -> (u16, Value) {
  send(
    router,
    "POST",
    &format!("/api/v1/environments/{environment_id}/secrets/DB_URL/reveal{query}"),
    super::grants_access::As::Token(token),
    None,
  )
  .await
}

#[tokio::test]
async fn reveal_resolves_references_only_when_asked_and_only_while_on() {
  let (_dir, state, router) = test_app().await;
  let (root, env) = instance(&state, &router).await;
  let dev = &env["payments/dev"];
  for (key, value) in [
    ("DB_USER", "app"),
    ("DB_URL", "pgsql://${DB_USER}:${DB_PASSWORD}@db"),
  ] {
    let (status, body) = send(
      &router,
      "PUT",
      &format!("/api/v1/environments/{dev}/secrets/{key}"),
      root.cli(),
      Some(json!({ "value": value })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
  }
  let (status, body) = reveal(&router, &root.token, dev, "").await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(
    body["data"]["value"],
    "pgsql://${DB_USER}:${DB_PASSWORD}@db"
  );
  // Filled in as an app gets it; a name with no secret stays as written.
  let (status, body) = reveal(&router, &root.token, dev, "?references=resolve").await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"]["value"], "pgsql://app:${DB_PASSWORD}@db");
  assert_eq!(body["data"]["version"], 1);
  // With the flag off, asking changes nothing.
  let off = with_features(
    &state,
    app::services::features::Features {
      secret_references: false,
      ..app::services::features::Features::all()
    },
  );
  let (status, body) = reveal(&off, &root.token, dev, "?references=resolve").await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(
    body["data"]["value"],
    "pgsql://${DB_USER}:${DB_PASSWORD}@db"
  );
  let (status, _) = reveal(&router, &root.token, dev, "?references=yes").await;
  assert_eq!(status, 400);
}

#[tokio::test]
async fn a_filled_in_reveal_says_why_each_reference_stays_as_written() {
  let (_dir, state, router) = test_app().await;
  let (root, env) = instance(&state, &router).await;
  let dev = &env["payments/dev"];
  for (key, value) in [
    ("DB_USER", "admin"),
    ("DB_URL", "pgsql://${DB_HOST}:${DB_USER}/${NOPE}"),
    ("DB_HOST", "get:${DB_URL}"),
  ] {
    let (status, body) = send(
      &router,
      "PUT",
      &format!("/api/v1/environments/{dev}/secrets/{key}"),
      root.cli(),
      Some(json!({ "value": value })),
    )
    .await;
    assert_eq!(status, 200, "{body}");
  }
  let (status, body) = reveal(&router, &root.token, dev, "?references=resolve").await;
  assert_eq!(status, 200, "{body}");
  assert_eq!(body["data"]["value"], "pgsql://${DB_HOST}:admin/${NOPE}");
  assert_eq!(
    body["data"]["unfilled"],
    json!([
      { "reference": "${DB_HOST}", "reason": "loop", "keys": ["DB_HOST", "DB_URL"] },
      { "reference": "${NOPE}", "reason": "missing" },
    ])
  );
  // The stored value isn't filled in, so it has nothing to explain.
  let (_, body) = reveal(&router, &root.token, dev, "").await;
  assert_eq!(body["data"].get("unfilled"), None);
}
