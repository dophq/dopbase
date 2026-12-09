use app::cli::{
  local_config::{ClientConfig, ResolvedServer, ServerSource},
  session::{self, Slot},
};
use std::{fs, path::PathBuf};
use tempfile::TempDir;

const TOKEN: &str = "dbs_test_marker_that_must_stay_encrypted";
const EMAIL: &str = "admin@dopbase.com";

fn server(
  directory: &TempDir,
  url: &str,
) -> ResolvedServer {
  ResolvedServer {
    url: url.into(),
    source: ServerSource::Argument,
    config_path: directory.path().join("dopbase.toml"),
    config: ClientConfig::default(),
    project_file: None,
  }
}

/// Where `server`'s login is kept.
pub(crate) fn login_path(server: &ResolvedServer) -> PathBuf {
  session::path(server, Slot::Login).unwrap()
}

#[test]
fn encrypted_session_round_trips_without_plaintext() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");

  session::save(&server, TOKEN, Some(EMAIL)).unwrap();

  let stored = fs::read(login_path(&server)).unwrap();
  assert!(
    !stored
      .windows(TOKEN.len())
      .any(|value| value == TOKEN.as_bytes())
  );
  assert!(
    !stored
      .windows(server.url.len())
      .any(|value| value == server.url.as_bytes())
  );
  assert!(
    !stored
      .windows(EMAIL.len())
      .any(|value| value == EMAIL.as_bytes())
  );
  let loaded = session::load(&server).unwrap().unwrap();
  assert_eq!(loaded.token, TOKEN);
  assert_eq!(loaded.email.as_deref(), Some(EMAIL));
  assert_eq!(
    fs::read(directory.path().join("session-key"))
      .unwrap()
      .len(),
    32
  );
}

#[test]
fn each_save_uses_a_fresh_nonce_and_replaces_the_token() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "http://localhost:8840");

  session::save(&server, "dbs_first", Some(EMAIL)).unwrap();
  let first = fs::read(login_path(&server)).unwrap();
  session::save(&server, "dbs_second", Some(EMAIL)).unwrap();
  let second = fs::read(login_path(&server)).unwrap();

  assert_ne!(first, second);
  assert_eq!(session::load(&server).unwrap().unwrap().token, "dbs_second");
}

#[test]
fn session_is_scoped_to_its_normalized_server() {
  let directory = TempDir::new().unwrap();
  let saved = server(&directory, "https://one.example.com");
  let other = server(&directory, "https://two.example.com");
  session::save(&saved, TOKEN, Some(EMAIL)).unwrap();

  assert!(session::load(&other).unwrap().is_none());
  assert_eq!(session::load(&saved).unwrap().unwrap().token, TOKEN);
}

#[test]
fn session_without_cached_email_remains_compatible() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, None).unwrap();

  let loaded = session::load(&server).unwrap().unwrap();
  assert_eq!(loaded.token, TOKEN);
  assert!(loaded.email.is_none());
}

#[test]
fn tampered_session_fails_closed_without_exposing_contents() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  let path = login_path(&server);
  let mut stored = fs::read(&path).unwrap();
  let last = stored.len() - 1;
  stored[last] ^= 1;
  fs::write(&path, stored).unwrap();

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("could not decrypt"), "{message}");
  assert!(!message.contains(TOKEN));
}

#[test]
fn missing_key_fails_closed_without_exposing_contents() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  fs::remove_file(directory.path().join("session-key")).unwrap();

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("session key is unavailable"), "{message}");
  assert!(!message.contains(TOKEN));
}

#[test]
fn unsupported_session_version_fails_closed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  let path = login_path(&server);
  let mut stored = fs::read(&path).unwrap();
  stored[8] = 3;
  fs::write(&path, stored).unwrap();

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("unsupported version"), "{message}");
  assert!(!message.contains(TOKEN));
}

#[test]
fn remove_is_idempotent_and_deletes_session_material() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();

  assert!(session::remove(&server).unwrap());
  assert!(!session::remove(&server).unwrap());

  assert!(!login_path(&server).exists());
  assert!(!directory.path().join("session-key").exists());
}

#[cfg(unix)]
#[test]
fn session_files_are_private_on_unix() {
  use std::os::unix::fs::PermissionsExt;

  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();

  assert_eq!(
    fs::metadata(directory.path()).unwrap().permissions().mode() & 0o777,
    0o700
  );

  let path = login_path(&server);
  assert_eq!(
    fs::metadata(path.parent().unwrap())
      .unwrap()
      .permissions()
      .mode()
      & 0o777,
    0o700
  );
  assert_eq!(
    fs::metadata(&path).unwrap().permissions().mode() & 0o777,
    0o600
  );
  assert_eq!(
    fs::metadata(directory.path().join("session-key"))
      .unwrap()
      .permissions()
      .mode()
      & 0o777,
    0o600
  );
}

#[test]
fn an_empty_token_is_never_saved() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");

  let message = session::save(&server, "", Some(EMAIL))
    .unwrap_err()
    .to_string();
  assert!(message.contains("empty session token"), "{message}");
  assert!(!login_path(&server).exists());
}

#[test]
fn saving_over_a_session_whose_key_is_gone_does_not_make_a_new_key() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  fs::remove_file(directory.path().join("session-key")).unwrap();

  let message = session::save(&server, "dbs_replacement", Some(EMAIL))
    .unwrap_err()
    .to_string();
  assert!(message.contains("session key is missing"), "{message}");
  assert!(!directory.path().join("session-key").exists());
}

#[test]
fn a_key_of_the_wrong_length_fails_closed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  fs::write(directory.path().join("session-key"), [7_u8; 16]).unwrap();

  let message = format!("{:#}", session::load(&server).err().unwrap());
  assert!(message.contains("exactly 32 bytes"), "{message}");
  assert!(!message.contains(TOKEN));
}

/// Writes `payload` encrypted with the saved key to `path`, laid out as
/// `version` of the session file with its `aad`.
pub(crate) fn write_encrypted(
  directory: &TempDir,
  path: &std::path::Path,
  version: u8,
  aad: &[u8],
  payload: &[u8],
) {
  use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
  };
  let key = fs::read(directory.path().join("session-key")).unwrap();
  let nonce = [3_u8; 24];
  let ciphertext = XChaCha20Poly1305::new(key.as_slice().into())
    .encrypt(XNonce::from_slice(&nonce), Payload { msg: payload, aad })
    .unwrap();
  let mut stored = b"DOPSESS\0".to_vec();
  stored.push(version);
  stored.extend_from_slice(&nonce);
  stored.extend_from_slice(&ciphertext);
  fs::write(path, stored).unwrap();
}

/// Writes `payload` over `server`'s login.
fn write_login(
  directory: &TempDir,
  server: &ResolvedServer,
  payload: &[u8],
) {
  write_encrypted(
    directory,
    &login_path(server),
    2,
    b"dopbase-cli-session-v2",
    payload,
  );
}

/// Writes `payload` as the single `session` file older versions kept.
pub(crate) fn write_legacy(
  directory: &TempDir,
  payload: &[u8],
) {
  write_encrypted(
    directory,
    &directory.path().join("session"),
    1,
    b"dopbase-cli-session-v1",
    payload,
  );
}

#[test]
fn a_session_that_decrypts_to_something_else_fails_closed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  write_login(&directory, &server, b"not a session");

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("session is invalid"), "{message}");
}

#[test]
fn a_session_with_an_empty_token_fails_closed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  write_login(
    &directory,
    &server,
    br#"{"server":"https://dopbase.example.com","token":""}"#,
  );

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("session is invalid"), "{message}");
}

#[test]
fn remove_reports_a_session_path_it_cannot_delete() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  fs::create_dir_all(login_path(&server)).unwrap();

  let message = session::remove(&server).unwrap_err().to_string();
  assert!(message.contains("failed to remove"), "{message}");
  assert!(login_path(&server).is_dir());
}

#[test]
fn logins_for_two_servers_are_kept_side_by_side() {
  let directory = TempDir::new().unwrap();
  let one = server(&directory, "https://one.example.com");
  let two = server(&directory, "https://two.example.com");
  session::save(&one, "dbs_one", None).unwrap();
  session::save(&two, "dbs_two", None).unwrap();

  assert_eq!(session::load(&one).unwrap().unwrap().token, "dbs_one");
  assert_eq!(session::load(&two).unwrap().unwrap().token, "dbs_two");
}

#[test]
fn logging_out_of_one_server_keeps_the_key_for_the_other() {
  let directory = TempDir::new().unwrap();
  let one = server(&directory, "https://one.example.com");
  let two = server(&directory, "https://two.example.com");
  session::save(&one, "dbs_one", None).unwrap();
  session::save(&two, "dbs_two", None).unwrap();

  assert!(session::remove(&one).unwrap());
  assert!(session::load(&one).unwrap().is_none());
  assert_eq!(session::load(&two).unwrap().unwrap().token, "dbs_two");
}

#[test]
fn a_folder_token_is_only_returned_for_its_server() {
  let directory = TempDir::new().unwrap();
  let folder = directory.path().join("checkout");
  let saved = server(&directory, "https://one.example.com");
  let other = server(&directory, "https://two.example.com");
  session::save_slot(&saved, Slot::Folder(&folder), "dpp_folder", None).unwrap();

  assert!(
    session::load_slot(&other, Slot::Folder(&folder))
      .unwrap()
      .is_none()
  );
  assert_eq!(
    session::load_slot(&saved, Slot::Folder(&folder))
      .unwrap()
      .unwrap()
      .token,
    "dpp_folder"
  );
}

#[test]
fn a_folder_token_is_not_the_login() {
  let directory = TempDir::new().unwrap();
  let folder = directory.path().join("checkout");
  let server = server(&directory, "https://one.example.com");
  session::save_slot(&server, Slot::Folder(&folder), "dpp_folder", None).unwrap();

  assert!(session::load(&server).unwrap().is_none());
  assert!(!session::is_saved(&server).unwrap());
  assert!(session::is_slot_saved(&server, Slot::Folder(&folder)).unwrap());
}

#[test]
fn an_old_single_login_moves_to_its_server_on_first_read() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  // The key from a real save, then the old file in its place.
  session::save(&server, "dbs_placeholder", None).unwrap();
  fs::remove_file(login_path(&server)).unwrap();
  write_legacy(
    &directory,
    br#"{"server_url":"https://dopbase.example.com","token":"dbs_legacy","email":"root@dopbase.com"}"#,
  );

  let loaded = session::load(&server).unwrap().unwrap();
  assert_eq!(loaded.token, "dbs_legacy");
  assert_eq!(loaded.email.as_deref(), Some("root@dopbase.com"));
  assert!(!directory.path().join("session").exists());
  assert!(login_path(&server).exists());
}

/// Two commands started together after an upgrade both find the old file.
/// The one that moves it second must not replace a login saved meanwhile.
#[test]
fn an_old_login_does_not_replace_a_newer_one_for_the_same_server() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, "dbs_newer", None).unwrap();
  write_legacy(
    &directory,
    br#"{"server_url":"https://dopbase.example.com","token":"dbs_legacy"}"#,
  );

  assert_eq!(session::load(&server).unwrap().unwrap().token, "dbs_newer");
  assert!(!directory.path().join("session").exists());
}

#[test]
fn an_old_login_for_another_server_moves_but_stays_with_it() {
  let directory = TempDir::new().unwrap();
  let active = server(&directory, "https://two.example.com");
  let previous = server(&directory, "https://one.example.com");
  session::save(&active, "dbs_placeholder", None).unwrap();
  fs::remove_file(login_path(&active)).unwrap();
  write_legacy(
    &directory,
    br#"{"server_url":"https://one.example.com","token":"dbs_legacy"}"#,
  );

  assert!(session::load(&active).unwrap().is_none());
  assert_eq!(
    session::load(&previous).unwrap().unwrap().token,
    "dbs_legacy"
  );
}

#[test]
fn logging_out_removes_an_old_login_without_reading_it() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  fs::write(directory.path().join("session"), b"damaged").unwrap();

  assert!(session::remove(&server).unwrap());
  assert!(!directory.path().join("session").exists());
}
