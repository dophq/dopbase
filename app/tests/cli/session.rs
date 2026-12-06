use app::cli::{
  local_config::{ClientConfig, ResolvedServer, ServerSource},
  session,
};
use std::fs;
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
  }
}

#[test]
fn encrypted_session_round_trips_without_plaintext() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");

  session::save(&server, TOKEN, Some(EMAIL)).unwrap();

  let stored = fs::read(directory.path().join("session")).unwrap();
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
  let first = fs::read(directory.path().join("session")).unwrap();
  session::save(&server, "dbs_second", Some(EMAIL)).unwrap();
  let second = fs::read(directory.path().join("session")).unwrap();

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
  let path = directory.path().join("session");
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
  let path = directory.path().join("session");
  let mut stored = fs::read(&path).unwrap();
  stored[8] = 2;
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

  assert!(!directory.path().join("session").exists());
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

  assert_eq!(
    fs::metadata(directory.path().join("session"))
      .unwrap()
      .permissions()
      .mode()
      & 0o777,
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
  assert!(!directory.path().join("session").exists());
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

/// Writes `payload` as a session encrypted with the saved key, the way
/// `session::save` lays it out.
fn write_encrypted(
  directory: &TempDir,
  payload: &[u8],
) {
  use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305, XNonce,
    aead::{Aead, Payload},
  };
  let key = fs::read(directory.path().join("session-key")).unwrap();
  let nonce = [3_u8; 24];
  let ciphertext = XChaCha20Poly1305::new(key.as_slice().into())
    .encrypt(
      XNonce::from_slice(&nonce),
      Payload {
        msg: payload,
        aad: b"dopbase-cli-session-v1",
      },
    )
    .unwrap();
  let mut stored = b"DOPSESS\0".to_vec();
  stored.push(1);
  stored.extend_from_slice(&nonce);
  stored.extend_from_slice(&ciphertext);
  fs::write(directory.path().join("session"), stored).unwrap();
}

#[test]
fn a_session_that_decrypts_to_something_else_fails_closed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  write_encrypted(&directory, b"not a session");

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("session is invalid"), "{message}");
}

#[test]
fn a_session_with_an_empty_token_fails_closed() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  session::save(&server, TOKEN, Some(EMAIL)).unwrap();
  write_encrypted(
    &directory,
    br#"{"server_url":"https://dopbase.example.com","token":""}"#,
  );

  let message = session::load(&server).err().unwrap().to_string();
  assert!(message.contains("session is invalid"), "{message}");
}

#[test]
fn remove_reports_a_session_path_it_cannot_delete() {
  let directory = TempDir::new().unwrap();
  let server = server(&directory, "https://dopbase.example.com");
  fs::create_dir(directory.path().join("session")).unwrap();

  let message = session::remove(&server).unwrap_err().to_string();
  assert!(message.contains("failed to remove"), "{message}");
  assert!(directory.path().join("session").is_dir());
}
