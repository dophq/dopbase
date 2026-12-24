use super::support::{Fixture, failure, output, success};
use reqwest::Method;

#[tokio::test(flavor = "multi_thread")]
async fn secret_commands_preserve_stdin_and_keep_metadata_private() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let value = " first line \r\nsecond line\n";
  let mut command = fixture.command();
  command.args([
    "--json",
    "secret",
    "set",
    "fixture/local",
    "API_KEY",
    "--stdin",
  ]);
  let saved = success(&output(command, Some(value.as_bytes())).await);
  assert_eq!(saved["version"], 1);
  let revealed = fixture
    .request(
      Method::POST,
      &format!("/api/v1/environments/{id}/secrets/API_KEY/reveal"),
      None,
    )
    .await;
  assert_eq!(revealed["value"], value);
  let mut command = fixture.command();
  command.args(["--json", "secret", "set", &id, "API_KEY", "--stdin"]);
  assert_eq!(
    success(&output(command, Some(value.as_bytes())).await)["version"],
    2
  );
  let listed = fixture.json(&["secret", "list", &id]).await;
  assert_eq!(listed[0]["key"], "API_KEY");
  assert_eq!(listed[0]["version"], 2);
  assert!(!listed.to_string().contains("first line"));
  let metadata = fixture.json(&["secret", "get", &id, "API_KEY"]).await;
  assert_eq!(metadata["key"], "API_KEY");
  assert_eq!(metadata["version"], 2);
  assert!(!metadata.to_string().contains("first line"));
  failure(
    &fixture.run(&["secret", "set", &id, "API_KEY"]).await,
    "use --stdin",
  );
  failure(
    &fixture.run(&["secret", "delete", &id, "API_KEY"]).await,
    "Pass --yes",
  );
  assert_eq!(
    fixture
      .json(&["secret", "delete", &id, "API_KEY", "--yes"])
      .await,
    serde_json::json!({"key": "API_KEY", "deleted": true})
  );
  assert!(
    fixture
      .json(&["secret", "list", &id])
      .await
      .as_array()
      .unwrap()
      .is_empty()
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn masked_secret_input_and_reveal_use_the_terminal() {
  use super::support::{PASSWORD, terminal::Terminal};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let mut command = fixture.command();
  command.args(["secret", "set", &id, "API_KEY"]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Secret value:", "masked-secret-marker\n");
  assert!(terminal.finish().success());
  assert!(!terminal.transcript.contains("masked-secret-marker"));
  let mut command = fixture.command();
  command.args(["secret", "get", &id, "API_KEY", "--reveal"]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Password:", &format!("{PASSWORD}\n"));
  assert!(terminal.finish().success());
  assert!(terminal.transcript.contains("masked-secret-marker"));
  assert!(!terminal.transcript.contains(PASSWORD));
}

#[tokio::test(flavor = "multi_thread")]
async fn agent_metadata_secret_commands_return_metadata_without_values() {
  use super::support::{Fixture, output, success};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture
    .request(
      reqwest::Method::PUT,
      &format!("/api/v1/environments/{id}/secrets/API_KEY"),
      Some(serde_json::json!({"value":"agent-secret-private-marker"})),
    )
    .await;
  let created = fixture.agent_token().await;
  let token = created["plaintextToken"].as_str().unwrap();
  for arguments in [
    vec!["secret", "list", "fixture/local"],
    vec!["secret", "get", &id, "API_KEY"],
  ] {
    let mut command = fixture.command();
    command
      .env("DOPBASE_TOKEN", token)
      .args(["--json"])
      .args(arguments);
    let result = output(command, None).await;
    let value = success(&result);
    let metadata = if value.is_array() { &value[0] } else { &value };
    assert_eq!(metadata["key"], "API_KEY");
    assert_eq!(metadata["version"], 1);
    assert!(metadata["createdAt"].is_string());
    assert!(metadata["updatedAt"].is_string());
    assert!(metadata.get("value").is_none());
    assert!(!String::from_utf8_lossy(&result.stdout).contains("agent-secret-private-marker"));
    assert!(!String::from_utf8_lossy(&result.stderr).contains("agent-secret-private-marker"));
    assert!(!String::from_utf8_lossy(&result.stdout).contains(token));
  }
}

async fn put_versions(
  fixture: &Fixture,
  id: &str,
  values: &[&str],
) {
  for value in values {
    fixture
      .request(
        Method::PUT,
        &format!("/api/v1/environments/{id}/secrets/API_KEY"),
        Some(serde_json::json!({ "value": value })),
      )
      .await;
  }
}

async fn current_value(
  fixture: &Fixture,
  id: &str,
) -> serde_json::Value {
  fixture
    .request(
      Method::POST,
      &format!("/api/v1/environments/{id}/secrets/API_KEY/reveal"),
      None,
    )
    .await["value"]
    .clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_history_pages_versions_without_values() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one", "marker-two", "marker-three"]).await;

  let result = fixture
    .run(&[
      "secret",
      "history",
      "fixture/local",
      "API_KEY",
      "--limit",
      "2",
    ])
    .await;
  assert!(result.status.success());
  let stdout = String::from_utf8_lossy(&result.stdout);
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(stdout.contains("VERSION"), "{stdout}");
  assert!(stdout.contains("STATUS"), "{stdout}");
  let rows: Vec<&str> = stdout
    .lines()
    .filter(|line| line.starts_with('v'))
    .collect();
  assert_eq!(rows.len(), 2, "{stdout}");
  assert!(
    rows[0].starts_with("v3") && rows[0].contains("current"),
    "{stdout}"
  );
  assert!(
    rows[1].starts_with("v2") && rows[1].contains("available"),
    "{stdout}"
  );
  assert!(rows[1].contains("updated") && rows[1].contains("admin@dopbase.com"));
  assert!(!stdout.contains("marker-"), "{stdout}");
  assert!(
    stderr.contains("Next page: dopbase secret history fixture/local API_KEY --limit 2 --before 2"),
    "{stderr}"
  );

  let page = fixture
    .json(&["secret", "history", &id, "API_KEY", "--before", "2"])
    .await;
  assert_eq!(page["items"].as_array().unwrap().len(), 1);
  assert_eq!(page["items"][0]["version"], 1);
  assert_eq!(page["items"][0]["changeType"], "created");
  assert!(page["nextBefore"].is_null());

  let version = fixture
    .json(&["secret", "get", &id, "API_KEY", "--version", "2"])
    .await;
  assert_eq!(version["version"], 2);
  assert_eq!(version["current"], false);
  assert!(version.get("value").is_none());
  failure(
    &fixture
      .run(&["secret", "get", &id, "API_KEY", "--version", "9"])
      .await,
    "version 9 of API_KEY was not found",
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_rollback_needs_an_explicit_version_and_yes_without_a_terminal() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one", "marker-two", "marker-three"]).await;

  failure(
    &fixture.run(&["secret", "rollback", &id, "API_KEY"]).await,
    "pass VERSION when running non-interactively",
  );
  failure(
    &fixture
      .run(&["secret", "rollback", &id, "API_KEY", "--yes"])
      .await,
    "--yes needs a VERSION",
  );
  failure(
    &fixture
      .run(&["secret", "rollback", &id, "API_KEY", "1"])
      .await,
    "Pass --yes",
  );
  failure(
    &fixture
      .run(&["secret", "rollback", &id, "API_KEY", "3", "--yes"])
      .await,
    "v3 is already the current value of API_KEY",
  );
  failure(
    &fixture
      .run(&["secret", "rollback", &id, "API_KEY", "8", "--yes"])
      .await,
    "version 8 of API_KEY was not found",
  );
  assert_eq!(current_value(&fixture, &id).await, "marker-three");

  let rolled_back = fixture
    .json(&[
      "secret",
      "rollback",
      "fixture/local",
      "API_KEY",
      "1",
      "--yes",
    ])
    .await;
  assert_eq!(rolled_back["version"], 4);
  assert_eq!(rolled_back["sourceVersion"], 1);
  assert_eq!(rolled_back["previousVersion"], 3);
  assert_eq!(current_value(&fixture, &id).await, "marker-one");

  let result = fixture
    .run(&["secret", "rollback", &id, "API_KEY", "3", "--yes"])
    .await;
  assert!(result.status.success());
  let stdout = String::from_utf8_lossy(&result.stdout);
  assert!(
    stdout.contains("Current:  v4  rolled back from v1"),
    "{stdout}"
  );
  assert!(
    stdout.contains("saved as v5 with the value from v3"),
    "{stdout}"
  );
  assert!(
    stdout.contains("Rolled back API_KEY to the value from v3. Current version: v5."),
    "{stdout}"
  );
  assert!(!stdout.contains("marker-"), "{stdout}");
  assert_eq!(current_value(&fixture, &id).await, "marker-three");
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_history_marks_versions_past_retention_as_expired() {
  let fixture = Fixture::with_config(|config| config.secret_history_versions = 2).await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one", "marker-two", "marker-three"]).await;

  let stdout = String::from_utf8_lossy(
    &fixture
      .run(&["secret", "history", &id, "API_KEY"])
      .await
      .stdout,
  )
  .into_owned();
  let v1 = stdout.lines().find(|line| line.starts_with("v1")).unwrap();
  assert!(v1.contains("expired"), "{stdout}");
  failure(
    &fixture
      .run(&["secret", "rollback", &id, "API_KEY", "1", "--yes"])
      .await,
    "past the retention limit",
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn secret_rollback_offers_restorable_versions_in_a_terminal() {
  use super::support::terminal::Terminal;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one", "marker-two", "marker-three"]).await;

  let mut command = fixture.command();
  command.args(["secret", "rollback", &id, "API_KEY"]);
  let mut terminal = Terminal::new(command);
  // The list starts at v2: the current version is not offered.
  terminal.reply("Roll back API_KEY to which version?", "\x1b[B\n");
  terminal.reply("Roll back API_KEY to v1?", "y\n");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert!(
    terminal
      .transcript
      .contains("saved as v4 with the value from v1")
  );
  assert!(!terminal.transcript.contains("marker-"));
  assert_eq!(current_value(&fixture, &id).await, "marker-one");

  let mut command = fixture.command();
  command.args(["secret", "rollback", &id, "API_KEY", "2"]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Roll back API_KEY to v2?", "n\n");
  assert!(!terminal.finish().success());
  assert_eq!(current_value(&fixture, &id).await, "marker-one");
}

/// An account without a password confirms plaintext access by approving a
/// code in the Admin UI, where single sign-on works.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn reveal_asks_for_browser_confirmation_when_the_account_has_no_password() {
  use super::support::{browser_credentials, terminal::Terminal};
  use app::cli::session;
  use serde_json::{Value, json};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture
    .request(
      reqwest::Method::PUT,
      &format!("/api/v1/environments/{id}/secrets/API_KEY"),
      Some(json!({"value":"browser-confirmed-marker"})),
    )
    .await;
  let (root_cookie, root_csrf) = browser_credentials(&fixture).await;
  let api = crate::commands::support::http();
  let member: Value = api
    .post(format!("{}/api/v1/users", fixture.url))
    .header("cookie", &root_cookie)
    .header("x-dopbase-csrf", &root_csrf)
    .json(&json!({"email":"member@dopbase.com","password":"correct-horse-456","role":"member"}))
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap()
    .json()
    .await
    .unwrap();
  api
    .put(format!("{}/api/v1/grants", fixture.url))
    .header("cookie", &root_cookie)
    .header("x-dopbase-csrf", &root_csrf)
    .json(&json!({"principalType":"user","principalId":member["data"]["id"],"scopeType":"environment","scope":id,"level":"read"}))
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
  let login = |kind: &'static str| {
    let api = api.clone();
    let url = fixture.url.clone();
    async move {
      api
        .post(format!("{url}/api/v1/auth/login"))
        .json(
          &json!({"email":"member@dopbase.com","password":"correct-horse-456","sessionKind":kind}),
        )
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
    }
  };
  let cli: Value = login("cli").await.json().await.unwrap();
  // The member's Admin UI tab, signed in while the account still had a
  // password; it approves the request later.
  let browser = login("browser").await;
  let cookie = browser
    .headers()
    .get("set-cookie")
    .unwrap()
    .to_str()
    .unwrap()
    .split(';')
    .next()
    .unwrap()
    .to_owned();
  let browser: Value = browser.json().await.unwrap();
  let csrf = browser["data"]["csrfToken"].as_str().unwrap().to_owned();
  session::save(
    &fixture.resolved(),
    cli["data"]["token"].as_str().unwrap(),
    Some("member@dopbase.com"),
  )
  .unwrap();

  // Make the member an SSO-only account: no password, one linked identity.
  let pool = fixture.state.db.pool();
  let now = chrono::Utc::now().to_rfc3339();
  sqlx::query("UPDATE users SET password_hash=NULL WHERE email='member@dopbase.com'")
    .execute(pool)
    .await
    .unwrap();
  sqlx::query("INSERT INTO sso_providers(id,preset,display_name,issuer,client_id,client_secret_ciphertext,client_secret_nonce,enabled,verified_at,created_at,updated_at) VALUES('sso_t','generic','Acme SSO','https://idp.example.com','client',x'00',x'00',1,?,?,?)")
    .bind(&now)
    .bind(&now)
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();
  sqlx::query("INSERT INTO user_identities(id,user_id,provider_id,issuer,subject,linked_via,created_at) SELECT 'idn_t',id,'sso_t','https://idp.example.com','member-subject','manual',? FROM users WHERE email='member@dopbase.com'")
    .bind(&now)
    .execute(pool)
    .await
    .unwrap();

  let mut command = fixture.command();
  command.args(["secret", "get", &id, "API_KEY", "--reveal"]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Waiting for approval", "");
  let code = regex::Regex::new(r"code=([A-Z]{4}-[A-Z]{4})")
    .unwrap()
    .captures(&terminal.transcript)
    .unwrap()[1]
    .to_owned();
  assert!(!terminal.transcript.contains("Password:"));
  api
    .post(format!("{}/api/v1/auth/cli/approve", fixture.url))
    .header("cookie", &cookie)
    .header("x-dopbase-csrf", &csrf)
    .json(&json!({"userCode":code}))
    .send()
    .await
    .unwrap()
    .error_for_status()
    .unwrap();
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert!(terminal.transcript.contains("browser-confirmed-marker"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn file_secrets_round_trip_through_set_and_get() {
  use super::support::{PASSWORD, terminal::Terminal};
  use std::{fs, os::unix::fs::PermissionsExt};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let directory = fixture.directory.path();
  // Windows line endings and the final newline have to survive.
  let pem = "-----BEGIN CERTIFICATE-----\r\nMIIBroundtrip\r\n-----END CERTIFICATE-----\n";
  let keystore: Vec<u8> = (0..=255).collect();
  let pem_path = directory.join("server.pem");
  let keystore_path = directory.join("release.jks");
  fs::write(&pem_path, pem).unwrap();
  fs::write(&keystore_path, &keystore).unwrap();

  let text = String::from_utf8(
    fixture
      .run(&[
        "secret",
        "set",
        &id,
        "TLS_CERT",
        "--file",
        pem_path.to_str().unwrap(),
      ])
      .await
      .stdout,
  )
  .unwrap();
  assert!(text.contains("Saved TLS_CERT"), "{text}");
  assert!(
    text.contains(&format!("server.pem ({} B, stored as text)", pem.len())),
    "{text}"
  );
  assert!(!text.contains("MIIBroundtrip"), "{text}");
  let saved = fixture
    .json(&[
      "secret",
      "set",
      &id,
      "KEYSTORE",
      "--file",
      keystore_path.to_str().unwrap(),
    ])
    .await;
  assert_eq!(
    saved["file"],
    serde_json::json!({ "name": "release.jks", "encoding": "base64", "size": 256 })
  );

  // Listings name the file and never show what is in it.
  let listed = String::from_utf8(fixture.run(&["secret", "list", &id]).await.stdout).unwrap();
  assert!(listed.contains("FILE"), "{listed}");
  assert!(listed.contains("release.jks (256 B, base64)"), "{listed}");
  assert!(listed.contains("server.pem"), "{listed}");
  let metadata = String::from_utf8(
    fixture
      .run(&["secret", "get", &id, "KEYSTORE"])
      .await
      .stdout,
  )
  .unwrap();
  assert!(metadata.contains("File:"), "{metadata}");
  assert!(
    metadata.contains("release.jks (256 B, base64)"),
    "{metadata}"
  );

  // --output writes the original bytes to a file only the user can read.
  let reveal = |key: &'static str, path: std::path::PathBuf, force: bool| {
    let mut command = fixture.command();
    command
      .args(["secret", "get", &id, key, "--reveal", "--output"])
      .arg(&path);
    if force {
      command.arg("--force");
    }
    let mut terminal = Terminal::new(command);
    terminal.reply("Password:", &format!("{PASSWORD}\n"));
    let status = terminal.finish();
    (status, terminal.transcript.clone())
  };
  let out_keystore = directory.join("out.jks");
  let (status, transcript) = reveal("KEYSTORE", out_keystore.clone(), false);
  assert!(status.success(), "{transcript}");
  assert!(transcript.contains("(256 B)"), "{transcript}");
  assert_eq!(fs::read(&out_keystore).unwrap(), keystore);
  assert_eq!(
    fs::metadata(&out_keystore).unwrap().permissions().mode() & 0o777,
    0o600
  );
  let out_pem = directory.join("out.pem");
  let (status, transcript) = reveal("TLS_CERT", out_pem.clone(), false);
  assert!(status.success(), "{transcript}");
  assert!(!transcript.contains("MIIBroundtrip"), "{transcript}");
  assert_eq!(fs::read_to_string(&out_pem).unwrap(), pem);

  // An existing file is kept unless --force is passed, and is refused
  // before the password prompt.
  fs::write(&out_pem, "mine").unwrap();
  let mut command = fixture.command();
  command
    .args(["secret", "get", &id, "TLS_CERT", "--reveal", "--output"])
    .arg(&out_pem);
  let mut terminal = Terminal::new(command);
  let status = terminal.finish();
  let transcript = &terminal.transcript;
  assert!(!status.success(), "{transcript}");
  assert!(transcript.contains("Pass --force"), "{transcript}");
  assert!(!transcript.contains("Password:"), "{transcript}");
  assert_eq!(fs::read_to_string(&out_pem).unwrap(), "mine");
  let (status, transcript) = reveal("TLS_CERT", out_pem.clone(), true);
  assert!(status.success(), "{transcript}");
  assert_eq!(fs::read_to_string(&out_pem).unwrap(), pem);

  // Files that can't be stored are refused before anything is sent.
  let empty = directory.join("empty.pem");
  fs::write(&empty, "").unwrap();
  let too_big = directory.join("cacerts.jks");
  fs::write(&too_big, vec![0xff; 60 * 1024]).unwrap();
  for (path, expected) in [
    (&empty, "empty.pem is empty."),
    (
      &too_big,
      "cacerts.jks is 60 KB. Binary files can be up to 48 KB because encoding makes them larger.",
    ),
  ] {
    failure(
      &fixture
        .run(&[
          "secret",
          "set",
          &id,
          "REFUSED",
          "--file",
          path.to_str().unwrap(),
        ])
        .await,
      expected,
    );
  }
  // Standard input carries text, so a keystore piped in points at --file.
  let mut command = fixture.command();
  command.args(["secret", "set", &id, "REFUSED", "--stdin"]);
  failure(&output(command, Some(&keystore)).await, "use --file <PATH>");
  let keys = fixture.json(&["secret", "list", &id]).await;
  assert_eq!(
    keys.as_array().unwrap().len(),
    2,
    "nothing refused was stored"
  );
}

use super::support::field;

#[tokio::test(flavor = "multi_thread")]
async fn secret_get_with_a_version_prints_that_version_s_metadata() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let directory = fixture.directory.path();
  for (name, content) in [("first.pem", "one"), ("second.pem", "two")] {
    let path = directory.join(name);
    std::fs::write(&path, content).unwrap();
    fixture
      .json(&[
        "secret",
        "set",
        &id,
        "TLS_CERT",
        "--file",
        path.to_str().unwrap(),
      ])
      .await;
  }
  let result = fixture
    .run(&["secret", "get", &id, "TLS_CERT", "--version", "1"])
    .await;
  assert!(result.status.success(), "{result:?}");
  let stdout = String::from_utf8(result.stdout).unwrap();
  assert_eq!(field(&stdout, "Version:"), "1");
  assert_eq!(field(&stdout, "Change:"), "created");
  assert_eq!(field(&stdout, "By:"), super::support::EMAIL);
  assert_eq!(field(&stdout, "Status:"), "available");
  assert!(field(&stdout, "File:").starts_with("first.pem"), "{stdout}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn secret_get_reveals_the_value_of_the_version_asked_for() {
  use super::support::{PASSWORD, terminal::Terminal};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one", "marker-two"]).await;
  let mut command = fixture.command();
  command.args([
    "secret",
    "get",
    &id,
    "API_KEY",
    "--version",
    "1",
    "--reveal",
  ]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Password:", &format!("{PASSWORD}\n"));
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert!(terminal.transcript.contains("marker-one"));
  assert!(!terminal.transcript.contains("marker-two"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn secret_get_reveal_with_json_prints_the_value_as_json() {
  use super::support::{PASSWORD, terminal::Terminal};
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one"]).await;
  let mut command = fixture.command();
  command.args(["--json", "secret", "get", &id, "API_KEY", "--reveal"]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Password:", &format!("{PASSWORD}\n"));
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert!(
    terminal.transcript.contains(r#""value": "marker-one""#),
    "{}",
    terminal.transcript
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn secret_get_refuses_output_with_json_for_any_version() {
  use super::support::terminal::Terminal;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one"]).await;
  let path = fixture.directory.path().join("value.txt");
  for version in [None, Some("1")] {
    let mut command = fixture.command();
    command
      .args(["--json", "secret", "get", &id, "API_KEY", "--reveal"])
      .arg("--output")
      .arg(&path);
    if let Some(version) = version {
      command.args(["--version", version]);
    }
    // Refused before the password prompt.
    let mut terminal = Terminal::new(command);
    assert!(!terminal.finish().success());
    assert!(
      terminal.transcript.contains("--output and --json"),
      "{}",
      terminal.transcript
    );
    assert!(
      !terminal.transcript.contains("Password:"),
      "{}",
      terminal.transcript
    );
    assert!(!path.exists(), "{version:?} wrote the value");
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_list_without_file_secrets_leaves_out_the_file_column() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one", "marker-two"]).await;
  let result = fixture.run(&["secret", "list", &id]).await;
  assert!(result.status.success(), "{result:?}");
  let stdout = String::from_utf8(result.stdout).unwrap();
  let mut lines = stdout.lines();
  assert_eq!(
    lines.next().unwrap().split_whitespace().collect::<Vec<_>>(),
    ["KEY", "VERSION", "UPDATED"]
  );
  assert_eq!(
    lines
      .next()
      .unwrap()
      .split_whitespace()
      .take(2)
      .collect::<Vec<_>>(),
    ["API_KEY", "2"]
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_delete_names_the_key_and_environment_it_removed() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one"]).await;
  let result = fixture
    .run(&["secret", "delete", "fixture/local", "API_KEY", "--yes"])
    .await;
  assert!(result.status.success(), "{result:?}");
  let stdout = String::from_utf8(result.stdout).unwrap();
  assert!(stdout.contains("API_KEY from fixture/local"), "{stdout}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn secret_rollback_in_a_terminal_stops_when_there_is_no_earlier_version() {
  use super::support::terminal::Terminal;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  put_versions(&fixture, &id, &["marker-one"]).await;
  let mut command = fixture.command();
  command.args(["secret", "rollback", &id, "API_KEY"]);
  let mut terminal = Terminal::new(command);
  assert!(!terminal.finish().success());
  assert!(
    terminal.transcript.contains("no earlier version"),
    "{}",
    terminal.transcript
  );
  assert_eq!(current_value(&fixture, &id).await, "marker-one");
}

/// A server that answers the secret routes with canned data, for answers the
/// real server no longer gives.
mod canned {
  use axum::{
    Json, Router,
    extract::Path,
    routing::{get, put},
  };
  use serde_json::{Value, json};

  fn data(value: Value) -> Json<Value> {
    Json(json!({ "data": value }))
  }

  /// `versions` is the history page. A PUT answers like a server that
  /// predates file secrets.
  pub async fn start(versions: Value) -> (String, tokio::task::JoinHandle<()>) {
    let router = Router::new()
      .route(
        "/api/v1/auth/session",
        get(|| async { data(json!({"email":"admin@dopbase.com"})) }),
      )
      .route(
        "/api/v1/environments/resolve",
        get(|| async {
          data(json!({
            "id": "env_canned",
            "projectId": "prj_canned",
            "projectName": "canned",
            "name": "local"
          }))
        }),
      )
      .route(
        "/api/v1/environments/{id}/secrets/{key}",
        put(|Path((_, key)): Path<(String, String)>| async move {
          data(json!({"key": key, "version": 1}))
        }),
      )
      .route(
        "/api/v1/environments/{id}/secrets/{key}/versions",
        get(move || {
          let versions = versions.clone();
          async move { data(json!({"items": versions})) }
        }),
      );
    super::super::support::serve(router).await
  }

  /// A server from before `generate`: a PUT must carry `value`, so axum
  /// refuses a body without it the way that server did.
  pub async fn start_without_generate() -> (String, tokio::task::JoinHandle<()>) {
    #[derive(serde::Deserialize)]
    struct OldSetSecret {
      #[expect(dead_code, reason = "only its presence is checked")]
      value: String,
    }
    let router = Router::new()
      .route(
        "/api/v1/auth/session",
        get(|| async { data(json!({"email":"admin@dopbase.com"})) }),
      )
      .route(
        "/api/v1/environments/resolve",
        get(|| async {
          data(json!({
            "id": "env_canned",
            "projectId": "prj_canned",
            "projectName": "canned",
            "name": "local"
          }))
        }),
      )
      .route(
        "/api/v1/environments/{id}/secrets/{key}",
        put(
          |Path((_, key)): Path<(String, String)>, Json(_): Json<OldSetSecret>| async move {
            data(json!({"key": key, "version": 1}))
          },
        ),
      );
    super::super::support::serve(router).await
  }

  /// A client directory signed in to `url`.
  pub fn signed_in(url: &str) -> tempfile::TempDir {
    use app::cli::{
      local_config::{ClientConfig, ResolvedServer, ServerSource},
      session,
    };
    let directory = tempfile::TempDir::new().unwrap();
    let server = ResolvedServer {
      url: url.into(),
      source: ServerSource::Argument,
      config_path: directory.path().join("dopbase.toml"),
      config: ClientConfig::default(),
      project_file: None,
    };
    session::save(&server, "dbc_canned-session", Some("admin@dopbase.com")).unwrap();
    directory
  }

  pub fn command(
    url: &str,
    directory: &tempfile::TempDir,
  ) -> std::process::Command {
    let mut command = super::super::support::command(directory.path());
    command.arg("--server").arg(url);
    command
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_set_warns_when_the_server_stored_a_file_as_a_plain_secret() {
  let (url, _server) = canned::start(serde_json::json!([])).await;
  let directory = canned::signed_in(&url);
  let path = directory.path().join("server.pem");
  std::fs::write(&path, "certificate").unwrap();
  let mut command = canned::command(&url, &directory);
  command.args([
    "secret",
    "set",
    "canned/local",
    "TLS_CERT",
    "--file",
    path.to_str().unwrap(),
  ]);
  let result = output(command, None).await;
  assert!(result.status.success(), "{result:?}");
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(stderr.contains("too old to remember files"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_set_generate_saves_a_value_it_never_prints() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let mut command = fixture.command();
  command.args(["secret", "set", &id, "API_KEY", "--generate=hex:16"]);
  let result = output(command, None).await;
  assert!(result.status.success(), "{result:?}");
  let value = current_value(&fixture, &id).await;
  let value = value.as_str().unwrap();
  assert_eq!(hex::decode(value).unwrap().len(), 16);
  let printed = format!(
    "{}{}",
    String::from_utf8_lossy(&result.stdout),
    String::from_utf8_lossy(&result.stderr)
  );
  assert!(printed.contains("hex, 16 bytes"), "{printed}");
  assert!(!printed.contains(value), "{printed}");
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_set_generate_json_output_never_holds_the_value() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let saved = fixture
    .json(&["secret", "set", &id, "API_KEY", "--generate"])
    .await;
  assert_eq!(saved["version"], 1);
  let value = current_value(&fixture, &id).await;
  let value = value.as_str().unwrap();
  assert!(!saved.to_string().contains(value), "{saved}");
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_set_generate_is_refused_by_a_server_without_generate() {
  let (url, _server) = canned::start_without_generate().await;
  let directory = canned::signed_in(&url);
  let mut command = canned::command(&url, &directory);
  command.args(["secret", "set", "canned/local", "API_KEY", "--generate"]);
  let result = output(command, None).await;
  assert!(!result.status.success(), "{result:?}");
  assert!(
    !String::from_utf8_lossy(&result.stdout).contains("Saved"),
    "{result:?}"
  );
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(stderr.contains("The server refused --generate"), "{stderr}");
}

/// The rows `secret history` prints for canned versions, newest first.
async fn history_rows(versions: serde_json::Value) -> Vec<String> {
  let (url, _server) = canned::start(versions).await;
  let directory = canned::signed_in(&url);
  let mut command = canned::command(&url, &directory);
  command.args(["secret", "history", "canned/local", "API_KEY"]);
  let result = output(command, None).await;
  assert!(result.status.success(), "{result:?}");
  String::from_utf8(result.stdout)
    .unwrap()
    .lines()
    .filter(|line| line.starts_with('v'))
    .map(str::to_owned)
    .collect()
}

/// One column of a history row. Columns are three or more spaces apart.
fn column(
  row: &str,
  index: usize,
) -> String {
  row
    .split("   ")
    .map(str::trim)
    .filter(|cell| !cell.is_empty())
    .nth(index)
    .unwrap()
    .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_history_labels_changes_the_server_left_unnamed() {
  let rows = history_rows(serde_json::json!([
    {"version": 2, "changeType": "rolled_back", "actorLabel": "a@dopbase.com", "current": true},
    {"version": 1, "actorLabel": "a@dopbase.com", "restorable": true}
  ]))
  .await;
  assert_eq!(column(&rows[0], 1), "rolled back");
  assert_eq!(column(&rows[1], 1), "-");
}

#[tokio::test(flavor = "multi_thread")]
async fn secret_history_names_an_actor_without_a_label_by_its_type() {
  let rows = history_rows(serde_json::json!([
    {"version": 2, "changeType": "updated", "actorType": "system", "current": true},
    {"version": 1, "changeType": "created", "actorType": "user", "restorable": true}
  ]))
  .await;
  assert_eq!(column(&rows[0], 2), "-");
  assert_eq!(column(&rows[1], 2), "user");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn pasted_secret_input_drops_only_the_last_line_ending() {
  use super::support::terminal::Terminal;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let mut command = fixture.command();
  command.args(["secret", "set", &id, "PASTED", "--stdin"]);
  let mut terminal = Terminal::new(command);
  terminal.reply("Ctrl+D", "line one\nline two\n\n\x04");
  assert!(terminal.finish().success(), "{}", terminal.transcript);

  let result = fixture
    .run(&["run", &id, "-c", "printf '%s|' \"$PASTED\""])
    .await;
  assert!(result.status.success(), "{result:?}");
  assert_eq!(
    String::from_utf8(result.stdout).unwrap(),
    "line one\nline two\n|"
  );
  fixture.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn without_an_environment_secret_commands_use_the_project_files() {
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let repo = fixture.checkout(serde_json::json!({
    "server": fixture.url,
    "project": "fixture",
    "environment": "local",
  }));

  let mut set = fixture.command_in(&repo);
  set.args(["--json", "secret", "set", "API_KEY", "--stdin"]);
  success(&output(set, Some(b"project-value")).await);
  let mut list = fixture.command_in(&repo);
  list.args(["--json", "secret", "list"]);
  let listed = success(&output(list, None).await);

  let keys = |value: &serde_json::Value| {
    value
      .as_array()
      .unwrap()
      .iter()
      .map(|item| item["key"].as_str().unwrap().to_owned())
      .collect::<Vec<_>>()
  };
  assert_eq!(keys(&listed), ["API_KEY"]);
  assert_eq!(
    keys(&fixture.json(&["secret", "list", &id]).await),
    ["API_KEY"]
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lone_environment_is_not_taken_for_a_key() {
  let fixture = Fixture::new().await;
  fixture.environment().await;
  failure(
    &fixture.run(&["secret", "set", "fixture/local"]).await,
    "KEY is missing. fixture/local is an environment, not a secret key. Run: dopbase secret set fixture/local API_KEY",
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_missing_key_hint_repeats_the_command_that_was_run() {
  let fixture = Fixture::new().await;
  fixture.environment().await;
  for command in ["get", "history", "delete"] {
    failure(
      &fixture.run(&["secret", command, "fixture/local"]).await,
      &format!("Run: dopbase secret {command} fixture/local API_KEY"),
    );
  }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_key_that_starts_with_a_digit_is_refused_before_any_prompt() {
  let fixture = Fixture::new().await;
  fixture.environment().await;
  failure(
    &fixture
      .run(&["secret", "set", "fixture/local", "1API_KEY"])
      .await,
    "1API_KEY isn't a secret key.",
  );
}
