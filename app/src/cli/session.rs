//! Saved credentials: one login per server, and tokens saved for a single
//! project folder. Each lives in its own encrypted file under the data
//! directory, and every file records the server it was saved for, so a token
//! is never sent to another server.

use super::local_config::ResolvedServer;
use crate::{config::ensure_data_dir, utils::private_file};
use anyhow::{Context, Result, bail};
use chacha20poly1305::{
  KeyInit, XChaCha20Poly1305, XNonce,
  aead::{Aead, Payload},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
  fs,
  io::ErrorKind,
  path::{Path, PathBuf},
};
use zeroize::Zeroizing;

const LOGINS_DIRECTORY: &str = "logins";
const FOLDERS_DIRECTORY: &str = "folders";
const SESSION_KEY_FILENAME: &str = "session-key";
const MAGIC: &[u8; 8] = b"DOPSESS\0";
const VERSION: u8 = 2;
const NONCE_LENGTH: usize = 24;
const KEY_LENGTH: usize = 32;
const HEADER_LENGTH: usize = MAGIC.len() + 1 + NONCE_LENGTH;
const AAD: &[u8] = b"dopbase-cli-session-v2";
/// The single login file Dopbase kept before logins were saved per server.
/// It is moved into `logins/` the first time it is found.
const LEGACY_SESSION_FILENAME: &str = "session";
const LEGACY_VERSION: u8 = 1;
const LEGACY_AAD: &[u8] = b"dopbase-cli-session-v1";

#[derive(Deserialize, Serialize)]
struct SessionPayload {
  server: String,
  token: String,
  #[serde(default, skip_serializing_if = "Option::is_none")]
  email: Option<String>,
  /// The project folder a folder token was saved for.
  #[serde(default, skip_serializing_if = "Option::is_none")]
  folder: Option<PathBuf>,
}

#[derive(Deserialize)]
struct LegacyPayload {
  server_url: String,
  token: String,
  #[serde(default)]
  email: Option<String>,
}

pub struct StoredSession {
  pub token: String,
  pub email: Option<String>,
}

/// Which saved credential a call reads or writes.
#[derive(Clone, Copy, Debug)]
pub enum Slot<'a> {
  /// Your login for the active server.
  Login,
  /// A token saved for one project folder, used only inside it.
  Folder(&'a Path),
}

/// The saved login for `server`.
pub fn load(server: &ResolvedServer) -> Result<Option<StoredSession>> {
  load_slot(server, Slot::Login)
}

/// The token saved for `slot`. A token saved for another server is not
/// returned, so it is never sent anywhere else.
pub fn load_slot(
  server: &ResolvedServer,
  slot: Slot<'_>,
) -> Result<Option<StoredSession>> {
  let directory = data_directory(server)?;
  migrate_legacy(directory)?;
  let path = slot_path(directory, &server.url, slot);
  let stored = match fs::read(&path) {
    Ok(stored) => stored,
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
    Err(error) => {
      return Err(error)
        .with_context(|| format!("failed to read saved session at {}", path.display()));
    }
  };
  let payload: SessionPayload = decrypt(directory, &stored, VERSION, AAD)?;
  if payload.token.is_empty() {
    bail!("saved Dopbase session is invalid. Run dopbase logout and dopbase login");
  }
  if payload.server != server.url {
    return Ok(None);
  }
  Ok(Some(StoredSession {
    token: payload.token,
    email: payload.email,
  }))
}

pub fn save(
  server: &ResolvedServer,
  token: &str,
  email: Option<&str>,
) -> Result<()> {
  save_slot(server, Slot::Login, token, email)
}

pub fn save_slot(
  server: &ResolvedServer,
  slot: Slot<'_>,
  token: &str,
  email: Option<&str>,
) -> Result<()> {
  if token.is_empty() {
    bail!("Dopbase refused to save an empty session token");
  }
  let directory = data_directory(server)?;
  migrate_legacy(directory)?;
  write_slot(
    directory,
    &slot_path(directory, &server.url, slot),
    &SessionPayload {
      server: server.url.clone(),
      token: token.into(),
      email: email.map(str::to_owned),
      folder: match slot {
        Slot::Login => None,
        Slot::Folder(folder) => Some(folder.to_path_buf()),
      },
    },
  )
}

/// Whether a login for `server` is on disk, without decrypting it, so a
/// damaged one still counts.
pub fn is_saved(server: &ResolvedServer) -> Result<bool> {
  is_slot_saved(server, Slot::Login)
}

pub fn is_slot_saved(
  server: &ResolvedServer,
  slot: Slot<'_>,
) -> Result<bool> {
  let directory = data_directory(server)?;
  Ok(
    slot_path(directory, &server.url, slot).exists()
      || (matches!(slot, Slot::Login) && directory.join(LEGACY_SESSION_FILENAME).exists()),
  )
}

/// Removes the login for `server`.
pub fn remove(server: &ResolvedServer) -> Result<bool> {
  remove_slot(server, Slot::Login)
}

/// Removes one saved credential. The shared key goes once no credential is
/// left to need it. An old single login file is removed with the login
/// without being read, so a damaged one can still be cleared.
pub fn remove_slot(
  server: &ResolvedServer,
  slot: Slot<'_>,
) -> Result<bool> {
  let directory = data_directory(server)?;
  let mut removed = remove_if_present(&slot_path(directory, &server.url, slot))?;
  if matches!(slot, Slot::Login) {
    removed |= remove_if_present(&directory.join(LEGACY_SESSION_FILENAME))?;
  }
  if !any_saved(directory)? {
    removed |= remove_if_present(&directory.join(SESSION_KEY_FILENAME))?;
  }
  Ok(removed)
}

/// Where the credential for `slot` is kept. For tests that inspect or damage
/// the file.
#[doc(hidden)]
pub fn path(
  server: &ResolvedServer,
  slot: Slot<'_>,
) -> Result<PathBuf> {
  Ok(slot_path(data_directory(server)?, &server.url, slot))
}

fn data_directory(server: &ResolvedServer) -> Result<&Path> {
  server
    .config_path
    .parent()
    .context("client configuration path has no parent directory")
}

/// A login is named by its server and a folder token by its server and its
/// folder. The server is in both names because the trust check and logout
/// only look for the file: a token saved before a project file switched
/// servers must not count as saved for the new one. The names are hashes,
/// so the paths don't show which servers or folders you use.
fn slot_path(
  directory: &Path,
  server: &str,
  slot: Slot<'_>,
) -> PathBuf {
  match slot {
    Slot::Login => directory
      .join(LOGINS_DIRECTORY)
      .join(format!("{:x}", Sha256::digest(server.as_bytes()))),
    // The NUL byte can't appear in a URL, so no other server and folder
    // pair hashes the same bytes.
    Slot::Folder(folder) => directory.join(FOLDERS_DIRECTORY).join(format!(
      "{:x}",
      Sha256::new()
        .chain_update(server.as_bytes())
        .chain_update([0])
        .chain_update(folder.as_os_str().as_encoded_bytes())
        .finalize()
    )),
  }
}

/// Whether any login or folder token is still saved.
fn any_saved(directory: &Path) -> Result<bool> {
  if directory.join(LEGACY_SESSION_FILENAME).exists() {
    return Ok(true);
  }
  for name in [LOGINS_DIRECTORY, FOLDERS_DIRECTORY] {
    let folder = directory.join(name);
    match fs::read_dir(&folder) {
      Ok(mut entries) => {
        if entries.next().is_some() {
          return Ok(true);
        }
      }
      Err(error) if error.kind() == ErrorKind::NotFound => {}
      Err(error) => {
        return Err(error).with_context(|| format!("failed to read {}", folder.display()));
      }
    }
  }
  Ok(false)
}

/// Moves the old single login file into `logins/`. The new file is written
/// before the old one is deleted, so a failure leaves the login in place.
///
/// Two commands started together after an upgrade can both read the old
/// file. A login already in `logins/` is newer than it, so it stays, and an
/// old file the other command already deleted counts as moved.
fn migrate_legacy(directory: &Path) -> Result<()> {
  let legacy_path = directory.join(LEGACY_SESSION_FILENAME);
  let stored = match fs::read(&legacy_path) {
    Ok(stored) => stored,
    Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
    Err(error) => {
      return Err(error)
        .with_context(|| format!("failed to read saved session at {}", legacy_path.display()));
    }
  };
  let legacy: LegacyPayload = decrypt(directory, &stored, LEGACY_VERSION, LEGACY_AAD)?;
  if legacy.token.is_empty() {
    bail!("saved Dopbase session is invalid. Run dopbase logout and dopbase login");
  }
  let login_path = slot_path(directory, &legacy.server_url, Slot::Login);
  if !login_path.exists() {
    write_slot(
      directory,
      &login_path,
      &SessionPayload {
        server: legacy.server_url,
        token: legacy.token,
        email: legacy.email,
        folder: None,
      },
    )?;
  }
  match fs::remove_file(&legacy_path) {
    Err(error) if error.kind() != ErrorKind::NotFound => {
      Err(error).with_context(|| format!("failed to remove {}", legacy_path.display()))
    }
    _ => Ok(()),
  }
}

fn decrypt<T: for<'de> Deserialize<'de>>(
  directory: &Path,
  stored: &[u8],
  version: u8,
  aad: &[u8],
) -> Result<T> {
  if stored.len() <= HEADER_LENGTH || &stored[..MAGIC.len()] != MAGIC {
    bail!("saved Dopbase session has an invalid format. Run dopbase logout and dopbase login");
  }
  if stored[MAGIC.len()] != version {
    bail!(
      "saved Dopbase session uses an unsupported version. Run dopbase logout and dopbase login"
    );
  }
  let key_path = directory.join(SESSION_KEY_FILENAME);
  let key = read_key(&key_path).with_context(|| {
    format!(
      "saved Dopbase session key is unavailable at {}. Run dopbase logout and dopbase login",
      key_path.display()
    )
  })?;
  let nonce_start = MAGIC.len() + 1;
  let nonce_end = nonce_start + NONCE_LENGTH;
  let cipher = XChaCha20Poly1305::new((&*key).into());
  let clear = cipher
    .decrypt(
      XNonce::from_slice(&stored[nonce_start..nonce_end]),
      Payload {
        msg: &stored[nonce_end..],
        aad,
      },
    )
    .map(Zeroizing::new)
    .map_err(|_| {
      anyhow::anyhow!(
        "could not decrypt saved Dopbase session. Run dopbase logout and dopbase login"
      )
    })?;
  serde_json::from_slice(&clear).map_err(|_| {
    anyhow::anyhow!("saved Dopbase session is invalid. Run dopbase logout and dopbase login")
  })
}

fn write_slot(
  directory: &Path,
  path: &Path,
  payload: &SessionPayload,
) -> Result<()> {
  secure_directory(directory)?;
  let parent = path
    .parent()
    .context("saved session path has no parent directory")?;
  secure_directory(parent)?;
  let key = load_or_create_key(&directory.join(SESSION_KEY_FILENAME), directory)?;
  let clear = Zeroizing::new(serde_json::to_vec(payload)?);
  let mut nonce = [0_u8; NONCE_LENGTH];
  getrandom::fill(&mut nonce)?;
  let cipher = XChaCha20Poly1305::new((&*key).into());
  let ciphertext = cipher
    .encrypt(
      XNonce::from_slice(&nonce),
      Payload {
        msg: &clear,
        aad: AAD,
      },
    )
    .map_err(|_| anyhow::anyhow!("failed to encrypt Dopbase session"))?;
  let mut envelope = Vec::with_capacity(HEADER_LENGTH + ciphertext.len());
  envelope.extend_from_slice(MAGIC);
  envelope.push(VERSION);
  envelope.extend_from_slice(&nonce);
  envelope.extend_from_slice(&ciphertext);
  private_file::write(path, &envelope, true)
}

fn secure_directory(path: &Path) -> Result<()> {
  ensure_data_dir(path)?;
  #[cfg(unix)]
  {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o700))
      .with_context(|| format!("failed to secure data directory {}", path.display()))?;
  }
  Ok(())
}

/// The shared key. A new one is made only while nothing is saved: a saved
/// credential whose key is gone can't be read again, and a new key would
/// hide that.
fn load_or_create_key(
  path: &Path,
  directory: &Path,
) -> Result<Zeroizing<[u8; KEY_LENGTH]>> {
  if path.exists() {
    return read_key(path);
  }
  if any_saved(directory)? {
    bail!("saved Dopbase session key is missing. Run dopbase logout and dopbase login");
  }
  let mut generated = Zeroizing::new([0_u8; KEY_LENGTH]);
  getrandom::fill(generated.as_mut_slice())?;
  if let Err(error) = private_file::write(path, generated.as_slice(), false) {
    if path.exists() {
      return read_key(path);
    }
    return Err(error);
  }
  Ok(generated)
}

/// The key as the 32 bytes the cipher takes, so nothing after this has to
/// check its length again.
fn read_key(path: &Path) -> Result<Zeroizing<[u8; KEY_LENGTH]>> {
  let stored = Zeroizing::new(fs::read(path)?);
  let mut key = Zeroizing::new([0_u8; KEY_LENGTH]);
  if stored.len() != KEY_LENGTH {
    bail!("session key must contain exactly {KEY_LENGTH} bytes");
  }
  key.copy_from_slice(&stored);
  Ok(key)
}

fn remove_if_present(path: &Path) -> Result<bool> {
  match fs::remove_file(path) {
    Ok(()) => Ok(true),
    Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
    Err(error) => Err(error)
      .with_context(|| format!("failed to remove saved session file at {}", path.display())),
  }
}
