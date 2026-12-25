use app::{
  cli::commands::init::{
    EnvCleanup, classify_entries, remove_env_if_unchanged, render_detection_summary,
    validate_interactive_target,
  },
  models::SecretInput,
};
use std::{path::Path, process::Command};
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

/// What the `dopbase.json` in `folder` says.
fn project_file(folder: &Path) -> serde_json::Value {
  serde_json::from_str(&std::fs::read_to_string(folder.join("dopbase.json")).unwrap()).unwrap()
}

/// The names of the environments in `project`.
async fn environments(
  fixture: &super::support::Fixture,
  project: &str,
) -> Vec<String> {
  fixture
    .json(&["env", "list", project])
    .await
    .as_array()
    .unwrap()
    .iter()
    .map(|environment| environment["name"].as_str().unwrap().to_owned())
    .collect()
}

/// `dopbase init` with `arguments`, in a terminal in `folder`.
#[cfg(unix)]
fn guided(
  fixture: &super::support::Fixture,
  folder: &Path,
  arguments: &[&str],
) -> super::support::terminal::Terminal {
  let mut command = fixture.command();
  command.current_dir(folder).arg("init").args(arguments);
  super::support::terminal::Terminal::new(command)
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
fn interactive_init_takes_a_project_and_an_environment() {
  assert_eq!(
    validate_interactive_target("billing/local").unwrap(),
    ("billing".to_owned(), "local".to_owned())
  );
  assert_eq!(
    validate_interactive_target("payment").unwrap_err(),
    "Environment target must use PROJECT/ENVIRONMENT, for example payment-service/local."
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
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided-private-marker\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "guided/local\r");
  terminal.reply("Create guided/local?", "y\r");
  terminal.reply("Import into Dopbase?", "y\r");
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
async fn guided_init_asks_again_after_a_name_it_cannot_use_and_after_a_no() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.json(&["project", "create", "shared"]).await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "no-environment\r");
  terminal.reply("must use PROJECT/ENVIRONMENT", "shared/local\r");
  terminal.reply("shared has no environment local. Create it?", "n\r");
  terminal.reply("Project/environment", "typo/local\r");
  terminal.reply("Create typo/local?", "n\r");
  terminal.reply("Project/environment", "fresh/local\r");
  terminal.reply("Create fresh/local?", "y\r");
  assert!(terminal.finish().success());
  assert_eq!(environments(&fixture, "fresh").await, ["local"]);
  assert!(environments(&fixture, "shared").await.is_empty());
  let projects = fixture.json(&["project", "list"]).await;
  assert_eq!(projects.as_array().unwrap().len(), 2, "{projects}");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_keeps_the_env_file_when_told_to() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided\nAPP_PORT=8080\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "kept/local\r");
  terminal.reply("Create kept/local?", "y\r");
  terminal.reply("Import into Dopbase?", "y\r");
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
async fn guided_init_keeps_the_env_file_when_you_cancel_the_question_about_it() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &["kept/local"]);
  terminal.reply("Create kept/local?", "y\r");
  terminal.reply("Import into Dopbase?", "y\r");
  terminal.reply("Delete .env now?", "\x03");
  assert_eq!(terminal.finish().code(), Some(0), "{}", terminal.transcript);
  assert!(source.exists());
  assert!(
    terminal
      .transcript
      .contains("dopbase run -- <your-command>"),
    "{}",
    terminal.transcript
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_leaves_an_env_file_that_changed_after_it_was_read() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "edited/local\r");
  terminal.reply("Create edited/local?", "y\r");
  // The question shows only after the file was read.
  terminal.reply("Import into Dopbase?", "y\r");
  std::fs::write(&source, b"API_KEY=edited-meanwhile\n").unwrap();
  terminal.reply("Delete .env now?", "y\r");
  assert!(terminal.finish().success());
  assert_eq!(
    std::fs::read(&source).unwrap(),
    b"API_KEY=edited-meanwhile\n"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_links_an_existing_environment_without_an_env_file() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "fixture/local\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert_eq!(
    project_file(working.path()),
    serde_json::json!({
      "$schema": "https://docs.dopbase.com/schema/dopbase.json",
      "server": fixture.url,
      "project": "fixture",
      "environment": "local",
    })
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_adds_a_missing_environment_to_an_existing_project() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "fixture/staging\r");
  terminal.reply("fixture has no environment staging. Create it?", "y\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  let mut names = environments(&fixture, "fixture").await;
  names.sort();
  assert_eq!(names, ["local", "staging"]);
  assert_eq!(project_file(working.path())["environment"], "staging");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_leaves_the_env_file_out_of_an_existing_project() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=local-copy\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "fixture/local\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert_eq!(
    fixture.json(&["secret", "list", &id]).await,
    serde_json::json!([])
  );
  assert!(source.exists());
  assert!(
    terminal
      .transcript
      .contains("dopbase import fixture/local .env --dry-run"),
    "{}",
    terminal.transcript
  );
}

/// The last command guided init prints, after linking `folder` to
/// `fixture/local`.
#[cfg(unix)]
async fn run_hint(
  fixture: &super::support::Fixture,
  folder: &Path,
  environment: &[(&str, &str)],
) -> (String, String) {
  let mut command = fixture.command();
  command
    .current_dir(folder)
    .envs(environment.iter().copied())
    .args(["init", "fixture/local"]);
  let mut terminal = super::support::terminal::Terminal::new(command);
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  let (_, hint) = terminal.transcript.rsplit_once("  dopbase").unwrap();
  (
    terminal.transcript.clone(),
    format!("dopbase{}", hint.trim_end()),
  )
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_names_the_environment_in_the_run_hint_when_the_branch_uses_another() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let folder = fixture.checkout(serde_json::json!({
    "server": fixture.url,
    "project": "fixture",
    "environment": "local",
    "branches": {"main": "production"},
  }));
  std::fs::create_dir(folder.join(".git")).unwrap();
  let head = folder.join(".git/HEAD");

  std::fs::write(&head, "ref: refs/heads/main\n").unwrap();
  let (transcript, hint) = run_hint(&fixture, &folder, &[]).await;
  assert_eq!(hint, "dopbase run fixture/local -- <your-command>");
  assert!(
    transcript.contains("Commands here use fixture/production (from branch main)"),
    "{transcript}"
  );

  std::fs::write(&head, "ref: refs/heads/feature\n").unwrap();
  let (_, hint) = run_hint(&fixture, &folder, &[]).await;
  assert_eq!(hint, "dopbase run -- <your-command>");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_names_the_environment_in_the_run_hint_when_dopbase_env_overrides_the_link() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let working = TempDir::new().unwrap();
  let (transcript, hint) = run_hint(&fixture, working.path(), &[("DOPBASE_ENV", "staging")]).await;
  assert_eq!(hint, "dopbase run fixture/local -- <your-command>");
  assert!(
    transcript.contains("Commands here use fixture/staging (from DOPBASE_ENV)"),
    "{transcript}"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_names_the_server_in_its_hints_when_the_folder_keeps_another_one() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let folder = fixture.checkout(serde_json::json!({
    "server": "https://example.dopbase.dev",
    "project": "fixture",
    "environment": "local",
  }));
  std::fs::write(folder.join(".env"), b"API_KEY=local-copy\n").unwrap();
  let mut terminal = guided(&fixture, &folder, &["fixture/local"]);
  terminal.reply("Replace ", "n\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  let server = &fixture.url;
  for hint in [
    format!("dopbase --server {server} import fixture/local .env --dry-run"),
    format!("dopbase --server {server} run fixture/local -- <your-command>"),
  ] {
    assert!(
      terminal.transcript.contains(&hint),
      "{hint}: {}",
      terminal.transcript
    );
  }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_creates_a_project_without_an_env_file() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "bare/local\r");
  terminal.reply("Create bare/local?", "y\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert_eq!(
    fixture.json(&["env", "show", "bare/local"]).await["secretCount"],
    0
  );
  assert_eq!(project_file(working.path())["project"], "bare");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_creates_the_project_without_secrets_when_the_import_is_declined() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  std::fs::write(&source, b"API_KEY=guided\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "empty/local\r");
  terminal.reply("Create empty/local?", "y\r");
  terminal.reply("Import into Dopbase?", "n\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert_eq!(
    fixture.json(&["env", "show", "empty/local"]).await["secretCount"],
    0
  );
  assert!(source.exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_treats_an_env_file_of_comments_as_none() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  std::fs::write(working.path().join(".env"), b"# API_KEY=\n\n  # later\n").unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "commented/local\r");
  terminal.reply("Create commented/local?", "y\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert_eq!(environments(&fixture, "commented").await, ["local"]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_treats_a_folder_named_env_as_none() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  std::fs::create_dir(working.path().join(".env")).unwrap();
  let mut terminal = guided(&fixture, working.path(), &["bare/local"]);
  terminal.reply("Create bare/local?", "y\r");
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert_eq!(environments(&fixture, "bare").await, ["local"]);
  assert_eq!(project_file(working.path())["project"], "bare");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_creates_nothing_for_an_invalid_env_file_unless_you_say_so() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  std::fs::write(
    working.path().join(".env"),
    b"API_KEY=kept\nnot a variable\n",
  )
  .unwrap();
  let mut terminal = guided(&fixture, working.path(), &["broken/local"]);
  terminal.reply("Create broken/local?", "y\r");
  // Enter takes the default.
  terminal.reply("Create it without .env?", "\r");
  assert_eq!(terminal.finish().code(), Some(130));
  assert!(
    terminal.transcript.contains("invalid .env entry on line 2"),
    "{}",
    terminal.transcript
  );
  assert_eq!(
    fixture.json(&["project", "list"]).await,
    serde_json::json!([])
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_creates_the_project_without_an_invalid_env_file_when_you_agree() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let source = working.path().join(".env");
  for (project, content) in [
    ("broken", &b"not a variable\n"[..]),
    ("binary", &b"API_KEY=\xff\n"[..]),
  ] {
    std::fs::write(&source, content).unwrap();
    let folder = working.path();
    let mut terminal = guided(&fixture, folder, &[&format!("{project}/local")]);
    terminal.reply(&format!("Create {project}/local?"), "y\r");
    terminal.reply("Create it without .env?", "y\r");
    assert!(terminal.finish().success(), "{}", terminal.transcript);
    let created = fixture
      .json(&["env", "show", &format!("{project}/local")])
      .await;
    assert_eq!(created["secretCount"], 0);
    assert_eq!(std::fs::read(&source).unwrap(), content);
    std::fs::remove_file(folder.join("dopbase.json")).unwrap();
  }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_stops_when_you_decline_the_name_you_passed() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &["typo/local"]);
  terminal.reply("Create typo/local?", "n\r");
  assert!(!terminal.finish().success());
  assert_eq!(
    fixture.json(&["project", "list"]).await,
    serde_json::json!([])
  );
  assert!(!working.path().join("dopbase.json").exists());
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_says_when_the_name_belongs_to_a_project_you_cannot_open() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  fixture.json(&["project", "create", "hidden"]).await;
  fixture.sign_in_member().await;
  sqlx::query(
    "INSERT INTO role_capabilities(role_id,capability) VALUES('rol_member','projects.create')",
  )
  .execute(fixture.state.db.pool())
  .await
  .unwrap();
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &["hidden/local"]);
  terminal.reply("You have no project named hidden.", "y\r");
  assert!(!terminal.finish().success());
  assert!(
    terminal
      .transcript
      .contains("Project hidden already exists, but you can't open it."),
    "{}",
    terminal.transcript
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_asks_a_member_to_get_access_when_they_cannot_create_the_project() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  fixture.json(&["project", "create", "hidden"]).await;
  fixture.sign_in_member().await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &["hidden/local"]);
  terminal.reply("You have no project named hidden.", "y\r");
  assert_eq!(terminal.finish().code(), Some(1));
  assert!(
    terminal
      .transcript
      .contains("You can't open a project named hidden, and this login or token can't create one."),
    "{}",
    terminal.transcript
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_does_not_offer_an_environment_to_a_member_who_cannot_add_it() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  // Protected, so a read grant on the project doesn't show it.
  fixture
    .request(
      reqwest::Method::POST,
      "/api/v1/projects/fixture/environments",
      Some(serde_json::json!({"name": "production", "protected": true})),
    )
    .await;
  fixture.sign_in_member().await;
  let working = TempDir::new().unwrap();
  let mut terminal = guided(&fixture, working.path(), &[]);
  terminal.reply("Project/environment", "fixture/production\r");
  terminal.reply(
    "fixture/production doesn't exist, or you can't open it.",
    "fixture/local\r",
  );
  assert!(terminal.finish().success(), "{}", terminal.transcript);
  assert!(
    !terminal.transcript.contains("Create it?"),
    "{}",
    terminal.transcript
  );
  assert_eq!(project_file(working.path())["environment"], "local");
}

#[tokio::test(flavor = "multi_thread")]
async fn init_links_an_existing_environment_from_a_script() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let id = fixture.environment().await;
  fixture
    .request(
      reqwest::Method::POST,
      &format!("/api/v1/environments/{id}/secrets/import"),
      Some(serde_json::json!({
        "mode": "merge",
        "dryRun": false,
        "entries": [{"key": "API_KEY", "value": "stored"}],
      })),
    )
    .await;
  let project = fixture.json(&["project", "show", "fixture"]).await;

  let linked = fixture.json(&["init", "fixture/local"]).await;

  let folder = app::cli::project_config::canonical(fixture.directory.path());
  assert_eq!(
    linked,
    serde_json::json!({
      "project": {"id": project["id"], "name": "fixture"},
      "environmentId": id,
      "secretCount": 1,
      "projectFile": folder.join("dopbase.json"),
    })
  );
  assert_eq!(project_file(&folder)["environment"], "local");
}

#[tokio::test(flavor = "multi_thread")]
async fn init_from_a_script_creates_nothing_for_an_unknown_environment() {
  use super::support::{Fixture, failure};
  let fixture = Fixture::new().await;
  fixture.environment().await;

  let result = fixture.run(&["init", "fixture/locla"]).await;

  failure(&result, "fixture/locla doesn't exist, or you can't open it");
  assert_eq!(environments(&fixture, "fixture").await, ["local"]);
  assert!(!fixture.directory.path().join("dopbase.json").exists());
}

/// What the message about a project file in the way says to put in it.
fn link_by_hand(stderr: &[u8]) -> String {
  let message = String::from_utf8_lossy(stderr);
  let (_, content) = message.split_once(":\n").unwrap();
  content.to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn init_from_a_script_links_the_folder_once_you_follow_its_message() {
  use super::support::{Fixture, failure};
  let fixture = Fixture::new().await;
  fixture.environment().await;
  for (name, other) in [
    ("dopbase.toml", "project = 'other'\n"),
    ("dopbase.json", r#"{"project": "other"}"#),
  ] {
    let existing = fixture.directory.path().join(name);
    std::fs::write(&existing, other).unwrap();

    let refused = fixture.run(&["init", "fixture/local"]).await;
    failure(&refused, "as it is. To link this folder,");
    assert_eq!(std::fs::read_to_string(&existing).unwrap(), other);

    std::fs::write(&existing, link_by_hand(&refused.stderr)).unwrap();
    let linked = fixture.run(&["init", "fixture/local"]).await;
    assert!(linked.status.success(), "{name}: {linked:?}");
    std::fs::remove_file(&existing).unwrap();
  }
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn init_with_json_fails_in_a_terminal_instead_of_asking_to_replace_a_file() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let existing = fixture.directory.path().join("dopbase.toml");
  std::fs::write(&existing, "project = 'other'\n").unwrap();

  let mut terminal = guided(
    &fixture,
    fixture.directory.path(),
    &["fixture/local", "--json"],
  );

  // A question would wait for an answer that never comes.
  assert_eq!(terminal.finish().code(), Some(1), "{}", terminal.transcript);
  assert_eq!(
    std::fs::read_to_string(&existing).unwrap(),
    "project = 'other'\n"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_names_both_project_files_before_it_replaces_them() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let folder = fixture.checkout(serde_json::json!({"project": "ignored"}));
  let toml = folder.join("dopbase.toml");
  std::fs::write(&toml, "project = 'other'\n").unwrap();

  let mut terminal = guided(&fixture, &folder, &["fixture/local"]);
  let question = format!(
    "Replace {} and {} to link this folder?",
    toml.display(),
    folder.join("dopbase.json").display()
  );
  terminal.reply("Replace ", "y\r");

  assert!(terminal.finish().success(), "{}", terminal.transcript);
  // The prompt breaks a question that is wider than the terminal.
  let transcript = terminal.transcript.replace("\r\n", "");
  assert!(transcript.contains(&question), "{transcript}");
  assert!(!toml.exists());
  assert_eq!(project_file(&folder)["project"], "fixture");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_keeps_the_old_project_file_when_the_new_one_cannot_be_written() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let working = TempDir::new().unwrap();
  let toml = working.path().join("dopbase.toml");
  std::fs::write(&toml, "project = 'other'\n").unwrap();
  // A folder in its place fails the write for root too, unlike permissions.
  std::fs::create_dir(working.path().join("dopbase.json")).unwrap();

  let mut terminal = guided(&fixture, working.path(), &["fixture/local"]);
  terminal.reply("Replace ", "y\r");

  assert_eq!(terminal.finish().code(), Some(1), "{}", terminal.transcript);
  assert_eq!(
    std::fs::read_to_string(&toml).unwrap(),
    "project = 'other'\n"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_takes_a_cancelled_replace_as_no_once_the_project_exists() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let working = TempDir::new().unwrap();
  let toml = working.path().join("dopbase.toml");
  std::fs::write(&toml, "project = 'other'\n").unwrap();

  let mut terminal = guided(&fixture, working.path(), &["fresh/local"]);
  terminal.reply("Create fresh/local?", "y\r");
  terminal.reply("Replace ", "\x1b");

  assert_eq!(terminal.finish().code(), Some(0), "{}", terminal.transcript);
  assert!(
    terminal
      .transcript
      .contains("as it is. To link this folder,"),
    "{}",
    terminal.transcript
  );
  assert!(
    terminal
      .transcript
      .contains("run fresh/local -- <your-command>"),
    "{}",
    terminal.transcript
  );
  assert_eq!(
    std::fs::read_to_string(&toml).unwrap(),
    "project = 'other'\n"
  );
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn guided_init_stops_when_you_cancel_the_replace_and_nothing_was_created() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let working = TempDir::new().unwrap();
  std::fs::write(working.path().join("dopbase.toml"), "project = 'other'\n").unwrap();

  let mut terminal = guided(&fixture, working.path(), &["fixture/local"]);
  terminal.reply("Replace ", "\x1b");

  assert_eq!(
    terminal.finish().code(),
    Some(130),
    "{}",
    terminal.transcript
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn init_from_a_file_prints_what_it_created_when_the_folder_cannot_be_linked() {
  use super::support::{Fixture, success};
  let fixture = Fixture::new().await;
  let source = fixture.directory.path().join("app.env");
  std::fs::write(&source, "API_KEY=first\n").unwrap();
  // A folder in its place fails the write for root too, unlike permissions.
  std::fs::create_dir(fixture.directory.path().join("dopbase.json")).unwrap();

  let result = fixture
    .run(&[
      "--json",
      "init",
      "storefront/development",
      "--from",
      source.to_str().unwrap(),
    ])
    .await;

  let created = success(&result);
  let environment = fixture
    .json(&["env", "show", "storefront/development"])
    .await;
  assert_eq!(created["environmentId"], environment["id"]);
  assert_eq!(created["projectFile"], serde_json::Value::Null);
  let stderr = String::from_utf8_lossy(&result.stderr);
  assert!(
    stderr.contains("storefront/development was created, but this folder isn't linked"),
    "{stderr}"
  );
  let retry = format!(
    "run `dopbase --server {} init storefront/development` here",
    fixture.url
  );
  assert!(stderr.contains(&retry), "{stderr}");
}

#[tokio::test(flavor = "multi_thread")]
async fn init_keeps_a_project_file_that_already_links_the_environment() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let folder = fixture.checkout(serde_json::json!({
    "server": fixture.url,
    "project": "fixture",
    "environment": "local",
    "branches": {"main": "production"},
  }));
  let before = std::fs::read_to_string(folder.join("dopbase.json")).unwrap();
  let mut command = fixture.command();
  command.current_dir(&folder).args(["init", "fixture/local"]);

  let result = super::support::output(command, None).await;

  assert!(result.status.success(), "{result:?}");
  assert_eq!(
    std::fs::read_to_string(folder.join("dopbase.json")).unwrap(),
    before
  );
}

/// Runs `init fixture/local` from a script, with `--server`, in a folder
/// whose project file holds `settings`, and expects it to refuse.
async fn refuses_to_link_over(
  fixture: &super::support::Fixture,
  settings: serde_json::Value,
) {
  let folder = fixture.checkout(settings.clone());
  let mut command = fixture.command();
  command.current_dir(&folder).args(["init", "fixture/local"]);

  let result = super::support::output(command, None).await;

  super::support::failure(&result, "as it is. To link this folder,");
  assert_eq!(project_file(&folder), settings);
}

#[tokio::test(flavor = "multi_thread")]
async fn init_refuses_a_project_file_that_names_another_environment() {
  let fixture = super::support::Fixture::new().await;
  fixture.environment().await;
  refuses_to_link_over(
    &fixture,
    serde_json::json!({
      "server": fixture.url,
      "project": "fixture",
      "environment": "staging",
    }),
  )
  .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn init_refuses_a_project_file_that_names_another_server() {
  let fixture = super::support::Fixture::new().await;
  fixture.environment().await;
  refuses_to_link_over(
    &fixture,
    serde_json::json!({
      "server": "https://example.dopbase.dev",
      "project": "fixture",
      "environment": "local",
    }),
  )
  .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn init_refuses_a_project_file_without_a_server_when_a_flag_picks_another_one() {
  let fixture = super::support::Fixture::new().await;
  fixture.environment().await;
  refuses_to_link_over(
    &fixture,
    serde_json::json!({"project": "fixture", "environment": "local"}),
  )
  .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn init_keeps_a_project_file_without_a_server_when_the_saved_one_is_used() {
  use super::support::Fixture;
  use app::cli::local_config::{self, ClientConfig};
  let fixture = Fixture::new().await;
  fixture.environment().await;
  local_config::write(
    &fixture.client_dir.join("dopbase.toml"),
    &ClientConfig {
      server: Some(fixture.url.clone()),
      ..ClientConfig::default()
    },
  )
  .unwrap();
  let settings = serde_json::json!({
    "project": "fixture",
    "environment": "local",
    "branches": {"main": "production"},
  });
  let folder = fixture.checkout(settings.clone());
  let mut command = fixture.command_in(&folder);
  command.args(["init", "fixture/local"]);

  let result = super::support::output(command, None).await;

  assert!(result.status.success(), "{result:?}");
  assert_eq!(project_file(&folder), settings);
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
  assert!(stderr.contains(r#"project = "storefront""#), "{stderr}");
}
