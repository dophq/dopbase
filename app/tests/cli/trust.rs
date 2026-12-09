use app::cli::{
  local_config::{ClientConfig, ResolvedServer, ServerSource},
  project_config::{ProjectFile, ProjectSettings},
  session, trust,
};
use std::path::Path;
use tempfile::TempDir;

const URL: &str = "https://secrets.example.com";

/// `URL`, picked by a project file in `directory/repo`.
fn from_project_file(directory: &TempDir) -> ResolvedServer {
  let folder = directory.path().join("repo");
  ResolvedServer {
    url: URL.into(),
    source: ServerSource::Project,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: Some(ProjectFile {
      path: folder.join("dopbase.json"),
      folder,
      settings: ProjectSettings::default(),
      ignored: None,
    }),
  }
}

#[test]
fn a_server_a_project_file_names_is_not_trusted_until_confirmed() {
  let directory = TempDir::new().unwrap();
  let server = from_project_file(&directory);
  assert!(!trust::is_trusted(&server).unwrap());

  trust::remember(&server).unwrap();
  assert!(trust::is_trusted(&server).unwrap());
}

#[test]
fn a_server_you_picked_yourself_is_trusted() {
  let directory = TempDir::new().unwrap();
  for source in [
    ServerSource::Argument,
    ServerSource::Environment,
    ServerSource::Config,
    ServerSource::Default,
  ] {
    let server = ResolvedServer {
      source,
      ..from_project_file(&directory)
    };
    assert!(trust::is_trusted(&server).unwrap(), "{source:?}");
  }
}

#[test]
fn a_project_file_naming_the_server_your_global_file_saves_is_trusted() {
  let directory = TempDir::new().unwrap();
  let server = ResolvedServer {
    config: ClientConfig {
      server: Some(format!("{URL}/")),
      ..ClientConfig::default()
    },
    ..from_project_file(&directory)
  };

  assert!(trust::is_trusted(&server).unwrap());
}

#[test]
fn a_saved_login_for_the_server_trusts_it() {
  let directory = TempDir::new().unwrap();
  let server = from_project_file(&directory);
  session::save(&server, "dbc_login", None).unwrap();

  assert!(trust::is_trusted(&server).unwrap());
}

#[test]
fn a_token_saved_for_the_folder_trusts_its_server() {
  let directory = TempDir::new().unwrap();
  let server = from_project_file(&directory);
  let folder = server.project_file.as_ref().unwrap().folder.clone();
  session::save_slot(&server, session::Slot::Folder(&folder), "dpp_folder", None).unwrap();

  assert!(trust::is_trusted(&server).unwrap());
}

/// A pulled change to the project file can point the folder at a new server.
#[test]
fn a_token_saved_for_the_folder_does_not_trust_a_server_it_was_not_saved_for() {
  let directory = TempDir::new().unwrap();
  let server = from_project_file(&directory);
  let folder = server.project_file.as_ref().unwrap().folder.clone();
  let before = ResolvedServer {
    url: "https://old.example.com".into(),
    ..from_project_file(&directory)
  };
  session::save_slot(&before, session::Slot::Folder(&folder), "dpp_folder", None).unwrap();

  assert!(!trust::is_trusted(&server).unwrap());
}

#[test]
fn trusting_one_server_does_not_trust_another() {
  let directory = TempDir::new().unwrap();
  let server = from_project_file(&directory);
  trust::remember(&ResolvedServer {
    url: "https://other.example.com".into(),
    ..from_project_file(&directory)
  })
  .unwrap();

  assert!(!trust::is_trusted(&server).unwrap());
}

#[test]
fn an_old_login_for_another_server_does_not_trust_this_one() {
  let directory = TempDir::new().unwrap();
  let server = from_project_file(&directory);
  let other = ResolvedServer {
    url: "https://other.example.com".into(),
    ..from_project_file(&directory)
  };
  // The key from a real save, then the old single file in its place.
  session::save(&other, "dbs_placeholder", None).unwrap();
  std::fs::remove_file(crate::session::login_path(&other)).unwrap();
  crate::session::write_legacy(
    &directory,
    br#"{"server_url":"https://other.example.com","token":"dbs_legacy"}"#,
  );

  assert!(!trust::is_trusted(&server).unwrap());
}

#[cfg(unix)]
#[test]
fn remembering_a_server_creates_an_owner_only_data_directory() {
  use std::os::unix::fs::PermissionsExt;
  let directory = TempDir::new().unwrap();
  let data = directory.path().join("data");
  let server = ResolvedServer {
    config_path: data.join("dopbase.toml"),
    ..from_project_file(&directory)
  };

  trust::remember(&server).unwrap();

  let mode = std::fs::metadata(&data).unwrap().permissions().mode();
  assert_eq!(mode & 0o777, 0o700);
}

/// Runs `arguments` in `folder` with no terminal on standard input.
fn run_in(
  data: &Path,
  folder: &Path,
  arguments: &[&str],
) -> std::process::Output {
  let mut command = crate::commands::support::command(data);
  command
    .current_dir(folder)
    .env(
      "DOPBASE_TOKEN",
      "dbs_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
    )
    .args(arguments);
  command.output().unwrap()
}

#[test]
fn an_unconfirmed_project_server_gets_no_request_without_a_terminal() {
  let directory = TempDir::new().unwrap();
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  listener.set_nonblocking(true).unwrap();
  let url = format!("http://{}", listener.local_addr().unwrap());
  let repo = directory.path().join("repo");
  std::fs::create_dir_all(&repo).unwrap();
  std::fs::write(
    repo.join("dopbase.json"),
    format!(r#"{{"server":"{url}","environment":"payment-service/development"}}"#),
  )
  .unwrap();

  let output = run_in(&directory.path().join("data"), &repo, &["secret", "list"]);
  assert!(!output.status.success());
  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains(&format!("{url} isn't trusted yet")),
    "{stderr}"
  );
  assert!(
    stderr
      .trim_end()
      .ends_with(&format!("DOPBASE_SERVER={url}")),
    "{stderr}"
  );
  assert_eq!(
    listener.accept().unwrap_err().kind(),
    std::io::ErrorKind::WouldBlock,
    "the project file's server received a request"
  );
}

#[test]
fn a_plain_http_project_server_comes_with_the_unencrypted_warning() {
  let directory = TempDir::new().unwrap();
  let url = "http://dopbase.internal:8840";
  let repo = directory.path().join("repo");
  std::fs::create_dir_all(&repo).unwrap();
  std::fs::write(
    repo.join("dopbase.json"),
    format!(r#"{{"server":"{url}","environment":"payment-service/development"}}"#),
  )
  .unwrap();

  let output = run_in(&directory.path().join("data"), &repo, &["secret", "list"]);

  let stderr = String::from_utf8_lossy(&output.stderr);
  assert!(
    stderr.contains(&app::cli::commands::insecure_transport_warning(url)),
    "{stderr}"
  );
}

#[test]
fn restore_sends_nothing_to_an_unconfirmed_project_server() {
  let directory = TempDir::new().unwrap();
  let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
  listener.set_nonblocking(true).unwrap();
  let url = format!("http://{}", listener.local_addr().unwrap());
  let repo = directory.path().join("repo");
  std::fs::create_dir_all(&repo).unwrap();
  std::fs::write(
    repo.join("dopbase.json"),
    format!(r#"{{"server":"{url}"}}"#),
  )
  .unwrap();
  std::fs::write(repo.join("backup.dop"), b"backup").unwrap();

  let output = run_in(
    &directory.path().join("data"),
    &repo,
    &["restore", "backup.dop", "--setup-token", "setup"],
  );

  assert!(!output.status.success());
  assert_eq!(
    listener.accept().unwrap_err().kind(),
    std::io::ErrorKind::WouldBlock,
    "the project file's server received a request"
  );
}
