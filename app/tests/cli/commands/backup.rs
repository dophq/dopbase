use tempfile::TempDir;
#[tokio::test]
async fn backup_rejects_when_server_is_offline() {
  use clap::Parser;

  let dir = TempDir::new().unwrap();
  let cli = app::cli::args::Cli::try_parse_from([
    "dopbase",
    "--data-dir",
    dir.path().to_str().unwrap(),
    "--server",
    "http://127.0.0.1:1",
    "backup",
  ])
  .unwrap();

  let err = app::cli::commands::execute(cli).await.unwrap_err();
  let msg = err.to_string();
  assert!(
    msg.contains("Cannot perform backup: Dopbase server at http://127.0.0.1:1 is not connected or offline (live status required)"),
    "unexpected message: {msg}"
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_download_writes_a_private_archive_without_overwriting_files() {
  use super::support::{Fixture, failure};
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let path = fixture.directory.path().join("snapshot.dop");
  let created = fixture
    .json(&["backup", "snapshot", "--output", path.to_str().unwrap()])
    .await;
  assert_eq!(created["key"], "snapshot.dop");
  assert_eq!(created["local_path"], path.to_str().unwrap());
  let contents = std::fs::read(&path).unwrap();
  assert!(contents.starts_with(b"DOPBASE_BK1\0"));
  assert_eq!(created["size"].as_u64().unwrap(), contents.len() as u64);
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
      std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
      0o600
    );
  }
  failure(
    &fixture
      .run(&["backup", "second", "--output", path.to_str().unwrap()])
      .await,
    "already exists. Pass --force to overwrite it",
  );
  assert_eq!(std::fs::read(&path).unwrap(), contents);
  // The file is checked before the server makes the backup.
  assert!(!fixture.data_dir.join("backups/second.dop").exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_force_replaces_an_existing_output_file() {
  use super::support::Fixture;
  let fixture = Fixture::new().await;
  let path = fixture.directory.path().join("snapshot.dop");
  std::fs::write(&path, b"older backup").unwrap();
  let created = fixture
    .json(&[
      "backup",
      "replacement",
      "-o",
      path.to_str().unwrap(),
      "--force",
    ])
    .await;
  assert_eq!(created["key"], "replacement.dop");
  assert_eq!(
    std::fs::read(&path).unwrap(),
    std::fs::read(fixture.data_dir.join("backups/replacement.dop")).unwrap()
  );
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_prints_the_archive_size_in_readable_units_and_where_it_was_saved() {
  use super::support::{Fixture, field};
  let fixture = Fixture::new().await;
  fixture.environment().await;
  let path = fixture.directory.path().join("snapshot.dop");
  let created = fixture
    .run(&["backup", "--output", path.to_str().unwrap()])
    .await;
  assert!(created.status.success());
  let size = std::fs::metadata(&path).unwrap().len();
  let expected = if size >= 1024 * 1024 {
    format!("{:.2} MiB", size as f64 / (1024.0 * 1024.0))
  } else {
    format!("{:.2} KiB", size as f64 / 1024.0)
  };
  assert_eq!(field(&created.stdout, "Size:"), expected);
  assert_eq!(field(&created.stdout, "Saved to:"), path.to_str().unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn backup_without_an_output_keeps_the_archive_on_the_server_only() {
  use super::support::{Fixture, field};
  let fixture = Fixture::new().await;
  let created = fixture.run(&["backup", "nightly"]).await;
  assert!(created.status.success());
  assert_eq!(field(&created.stdout, "Filename:"), "nightly.dop");
  assert!(
    !String::from_utf8_lossy(&created.stdout).contains("Saved to:"),
    "{}",
    String::from_utf8_lossy(&created.stdout)
  );
}
