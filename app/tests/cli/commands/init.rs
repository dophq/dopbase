use app::{
  cli::commands::init::{
    EnvCleanup, classify_entries, remove_env_if_unchanged, render_detection_summary,
    validate_interactive_target,
  },
  models::SecretInput,
};
use std::{collections::HashSet, process::Command};
use tempfile::TempDir;

fn entries(keys: &[&str]) -> Vec<SecretInput> {
  keys
    .iter()
    .map(|key| SecretInput {
      key: (*key).into(),
      value: "private-test-value".into(),
    })
    .collect()
}

#[test]
fn interactive_init_classifies_sensitive_names_without_reading_values() {
  let detected = entries(&[
    "API_KEY",
    "stripe_secret",
    "AUTH_TOKEN",
    "DATABASE_URL",
    "AWS_ACCESS_KEY_ID",
    "client_password",
    "CREDENTIALS",
    "PRIVATE_KEY_PATH",
    "DB_URL",
    "APP_PORT",
    "LOG_LEVEL",
    "PUBLIC_ORIGIN",
  ]);

  assert_eq!(classify_entries(&detected), (9, 3));
  assert_eq!(
    render_detection_summary(12, 9, 3),
    "12 variables detected\n9 appear sensitive\n3 appear non-sensitive"
  );
  assert_eq!(
    render_detection_summary(1, 1, 0),
    "1 variable detected\n1 appears sensitive\n0 appear non-sensitive"
  );
  assert_eq!(
    render_detection_summary(2, 1, 1),
    "2 variables detected\n1 appears sensitive\n1 appears non-sensitive"
  );
}

#[test]
fn interactive_init_validates_targets_and_rejects_existing_projects() {
  let existing = HashSet::from(["payment-service".to_owned()]);

  assert_eq!(
    validate_interactive_target("billing/local", &existing).unwrap(),
    ("billing".to_owned(), "local".to_owned())
  );
  assert_eq!(
    validate_interactive_target("payment", &existing).unwrap_err(),
    "Environment target must use PROJECT/ENVIRONMENT, for example payment-service/local."
  );
  assert_eq!(
    validate_interactive_target("payment-service/local", &existing).unwrap_err(),
    "Project payment-service already exists. Enter a different project name."
  );
}

#[test]
fn interactive_init_deletes_only_the_file_that_was_imported() {
  let directory = TempDir::new().unwrap();
  let path = directory.path().join(".env");
  let imported = b"API_KEY=original\n";

  std::fs::write(&path, imported).unwrap();
  assert_eq!(
    remove_env_if_unchanged(&path, imported).unwrap(),
    EnvCleanup::Deleted
  );
  assert!(!path.exists());
  assert_eq!(
    remove_env_if_unchanged(&path, imported).unwrap(),
    EnvCleanup::Missing
  );

  std::fs::write(&path, b"API_KEY=changed\n").unwrap();
  assert_eq!(
    remove_env_if_unchanged(&path, imported).unwrap(),
    EnvCleanup::Changed
  );
  assert_eq!(std::fs::read(&path).unwrap(), b"API_KEY=changed\n");
}

#[test]
fn zero_argument_init_explains_non_interactive_usage_before_connecting() {
  let directory = TempDir::new().unwrap();
  let output = Command::new(env!("CARGO_BIN_EXE_dopbase"))
    .args(["--data-dir", directory.path().to_str().unwrap(), "init"])
    .output()
    .unwrap();

  assert!(!output.status.success(), "{output:?}");
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("interactive init requires a terminal"),
    "{stderr}"
  );
  assert!(stderr.contains("--from"), "{stderr}");
}

#[tokio::test(flavor = "multi_thread")]
async fn init_reads_yaml_from_stdin_and_sends_string_entries() {
  use super::support::{Fixture, output, success};
  use reqwest::Method;
  let fixture = Fixture::new().await;
  let mut command = fixture.command();
  command.args([
    "--json",
    "init",
    "storefront/development",
    "--from",
    "-",
    "--format",
    "yaml",
  ]);
  let result = output(
    command,
    Some(b"API_KEY: secret-value-marker\nEMPTY: \"\"\n"),
  )
  .await;
  let created = success(&result);
  assert_eq!(created["project"]["name"], "storefront");
  assert_eq!(created["secretCount"], 2);
  let id = created["environmentId"].as_str().unwrap();
  for (key, value) in [("API_KEY", "secret-value-marker"), ("EMPTY", "")] {
    let data = fixture
      .request(
        Method::POST,
        &format!("/api/v1/environments/{id}/secrets/{key}/reveal"),
        None,
      )
      .await;
    assert_eq!(data["value"], value);
  }
  assert!(!String::from_utf8_lossy(&result.stdout).contains("secret-value-marker"));
  assert!(!String::from_utf8_lossy(&result.stderr).contains("secret-value-marker"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_imports_and_deletes_the_source_only_after_confirmation() {
  use super::support::{Fixture, terminal::Terminal};
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided-private-marker\n").unwrap();
  let mut command = fixture.command();
  command.current_dir(working.path()).arg("init");
  let mut terminal = Terminal::new(command);
  terminal.reply("Import into Dopbase?", "n\r");
  assert!(terminal.finish().success());
  assert!(
    fixture
      .json(&["project", "list"])
      .await
      .as_array()
      .unwrap()
      .is_empty()
  );
  assert!(source.exists());
  let mut command = fixture.command();
  command.current_dir(working.path()).arg("init");
  let mut terminal = Terminal::new(command);
  terminal.reply("Import into Dopbase?", "y\r");
  terminal.reply("Project/environment", "guided/local\r");
  terminal.reply("Delete .env now?", "y\r");
  assert!(terminal.finish().success());
  assert!(!terminal.transcript.contains("guided-private-marker"));
  assert!(!source.exists());
  let project = fixture.json(&["project", "show", "guided"]).await;
  assert_eq!(project["name"], "guided");
  let environment = fixture.json(&["env", "show", "guided/local"]).await;
  let id = environment["id"].as_str().unwrap();
  assert_eq!(
    fixture.json(&["secret", "list", id]).await[0]["key"],
    "API_KEY"
  );
}

#[test]
fn interactive_init_refuses_json_output_before_connecting() {
  let directory = TempDir::new().unwrap();
  let output = Command::new(env!("CARGO_BIN_EXE_dopbase"))
    .args([
      "--data-dir",
      directory.path().to_str().unwrap(),
      "--server",
      "http://127.0.0.1:1",
      "--json",
      "init",
    ])
    .output()
    .unwrap();

  assert!(!output.status.success(), "{output:?}");
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains("interactive init does not support --json"),
    "{stderr}"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn init_prints_the_ids_it_created_and_how_many_secrets_it_stored() {
  use super::support::{Fixture, field};
  let fixture = Fixture::new().await;
  let source = fixture.directory.path().join("app.env");
  std::fs::write(&source, "API_KEY=first\nAPP_PORT=8080\n").unwrap();
  let created = fixture
    .run(&[
      "init",
      "storefront/development",
      "--from",
      source.to_str().unwrap(),
    ])
    .await;
  assert!(created.status.success());
  let project = fixture.json(&["project", "show", "storefront"]).await;
  let environment = fixture
    .json(&["env", "show", "storefront/development"])
    .await;
  assert_eq!(field(&created.stdout, "Project ID:"), project["id"]);
  assert_eq!(field(&created.stdout, "Environment ID:"), environment["id"]);
  assert_eq!(field(&created.stdout, "Secrets:"), "2");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_asks_again_after_a_target_it_cannot_use() {
  use super::support::{Fixture, terminal::Terminal};
  let fixture = Fixture::new().await;
  fixture.json(&["project", "create", "taken"]).await;
  let working = TempDir::new().unwrap();
  std::fs::write(working.path().join(".env"), b"API_KEY=guided\n").unwrap();
  let mut command = fixture.command();
  command.current_dir(working.path()).arg("init");
  let mut terminal = Terminal::new(command);
  terminal.reply("Import into Dopbase?", "y\r");
  terminal.reply("Project/environment", "no-environment\r");
  terminal.reply("Project/environment", "taken/local\r");
  terminal.reply("Project/environment", "fresh/local\r");
  terminal.reply("Delete .env now?", "y\r");
  assert!(terminal.finish().success());
  assert_eq!(
    fixture.json(&["env", "show", "fresh/local"]).await["name"],
    "local"
  );
  assert!(
    fixture
      .json(&["env", "list", "taken"])
      .await
      .as_array()
      .unwrap()
      .is_empty()
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_keeps_the_env_file_when_told_to() {
  use super::support::{Fixture, terminal::Terminal};
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided\nAPP_PORT=8080\n").unwrap();
  let mut command = fixture.command();
  command.current_dir(working.path()).arg("init");
  let mut terminal = Terminal::new(command);
  terminal.reply("Import into Dopbase?", "y\r");
  terminal.reply("Project/environment", "kept/local\r");
  terminal.reply("Delete .env now?", "n\r");
  assert!(terminal.finish().success());
  assert!(
    terminal.transcript.contains("Imported 2 variables"),
    "{}",
    terminal.transcript
  );
  assert_eq!(
    std::fs::read(&source).unwrap(),
    b"API_KEY=guided\nAPP_PORT=8080\n"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_leaves_an_env_file_that_changed_after_it_was_read() {
  use super::support::{Fixture, terminal::Terminal};
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided\n").unwrap();
  let mut command = fixture.command();
  command.current_dir(working.path()).arg("init");
  let mut terminal = Terminal::new(command);
  terminal.reply("Import into Dopbase?", "y\r");
  terminal.reply("Project/environment", "edited/local\r");
  std::fs::write(&source, b"API_KEY=edited-meanwhile\n").unwrap();
  terminal.reply("Delete .env now?", "y\r");
  assert!(terminal.finish().success());
  assert_eq!(
    std::fs::read(&source).unwrap(),
    b"API_KEY=edited-meanwhile\n"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn init_links_the_folder_it_runs_in() {
  use super::support::{Fixture, success};
  let fixture = Fixture::new().await;
  let source = fixture.directory.path().join("app.env");
  std::fs::write(&source, "API_KEY=first\n").unwrap();
  let mut command = fixture.command();
  command.args([
    "--json",
    "init",
    "storefront/development",
    "--from",
    source.to_str().unwrap(),
  ]);
  let created = success(&command.output().unwrap());

  // The CLI reports the folder with symlinks such as macOS's /var resolved.
  let folder = app::cli::project_config::canonical(fixture.directory.path());
  let path = folder.join("dopbase.json");
  assert_eq!(created["projectFile"], path.display().to_string());
  let linked: serde_json::Value =
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
  assert_eq!(
    linked,
    serde_json::json!({
      "$schema": "https://docs.dopbase.com/schema/dopbase.json",
      "server": fixture.url,
      "project": "storefront",
      "environment": "development",
    })
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn init_trusts_the_server_it_links_the_folder_to() {
  use super::support::{Fixture, success};
  let fixture = Fixture::new().await;
  let source = fixture.directory.path().join("app.env");
  std::fs::write(&source, "API_KEY=first\n").unwrap();
  let mut command = fixture.command();
  command.args([
    "--json",
    "init",
    "storefront/development",
    "--from",
    source.to_str().unwrap(),
  ]);
  success(&command.output().unwrap());
  // Signed in with DOPBASE_TOKEN only: no saved login, nothing in the
  // global file.
  std::fs::remove_file(fixture.login_file()).unwrap();

  let folder = app::cli::project_config::canonical(fixture.directory.path());
  let server = app::cli::local_config::ResolvedServer {
    source: app::cli::local_config::ServerSource::Project,
    project_file: app::cli::project_config::find(&folder, &fixture.client_dir.join("dopbase.toml"))
      .unwrap(),
    ..fixture.resolved()
  };
  assert!(app::cli::trust::is_trusted(&server).unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn init_leaves_a_project_file_already_there_without_a_terminal() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let folder = app::cli::project_config::canonical(fixture.directory.path());
  let existing = folder.join("dopbase.toml");
  std::fs::write(&existing, "project = 'other'\n").unwrap();
  let source = fixture.directory.path().join("app.env");
  std::fs::write(&source, "API_KEY=first\n").unwrap();

  let result = fixture
    .run(&[
      "init",
      "storefront/development",
      "--from",
      source.to_str().unwrap(),
    ])
    .await;
  assert!(result.status.success(), "{result:?}");
  assert_eq!(
    std::fs::read_to_string(&existing).unwrap(),
    "project = 'other'\n"
  );
  assert!(!fixture.directory.path().join("dopbase.json").exists());
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(
    stderr.contains(&format!("Left {} as it is.", existing.display())),
    "{stderr}"
  );
  assert!(stderr.contains(r#""project": "storefront""#), "{stderr}");
}
