use std::{
  fs::{self, OpenOptions},
  io::{ErrorKind, Write},
  path::{Path, PathBuf},
};

#[cfg(unix)]
use std::fs::File;

use anyhow::{Context, Result, bail};

/// Atomically writes a mode-0600 file through a unique sibling temporary.
/// `replace = false` commits with `hard_link`, whose destination creation is
/// atomic and cannot overwrite a file created by a competing process.
pub fn write(
  path: &Path,
  contents: &[u8],
  replace: bool,
) -> Result<()> {
  let mode = if replace {
    ExistingFile::Replace
  } else {
    ExistingFile::Reject
  };
  write_with_mode(path, contents, mode).map(|_| ())
}

/// Create a private file atomically, leaving an existing destination untouched.
/// Returns true when created, or false when the destination already exists.
pub fn write_if_missing(
  path: &Path,
  contents: &[u8],
) -> Result<bool> {
  match fs::symlink_metadata(path) {
    Ok(_) => return Ok(false),
    Err(error) if error.kind() == ErrorKind::NotFound => {}
    Err(error) => {
      return Err(error).with_context(|| format!("failed to inspect {}", path.display()));
    }
  }
  write_with_mode(path, contents, ExistingFile::Preserve)
}

#[derive(Clone, Copy)]
enum ExistingFile {
  Replace,
  Reject,
  Preserve,
}

fn write_with_mode(
  path: &Path,
  contents: &[u8],
  mode: ExistingFile,
) -> Result<bool> {
  let mut pending = Pending::open(path, mode)?;
  pending.write_all(contents)?;
  pending.finish()
}

/// A private file written in pieces. It grows in a unique sibling temporary
/// with mode 0600, and nothing appears at the destination until
/// [`Pending::commit`]. Dropping it uncommitted removes the temporary.
pub struct Pending {
  path: PathBuf,
  temporary: PathBuf,
  file: fs::File,
  mode: ExistingFile,
  committed: bool,
}

impl Pending {
  /// Start writing `path`. With `replace = false` a destination that
  /// already exists is refused now, before any work, and again at commit,
  /// where the hard link decides a race with another writer.
  pub fn create(
    path: &Path,
    replace: bool,
  ) -> Result<Self> {
    Self::open(
      path,
      if replace {
        ExistingFile::Replace
      } else {
        ExistingFile::Reject
      },
    )
  }

  fn open(
    path: &Path,
    mode: ExistingFile,
  ) -> Result<Self> {
    let open = || {
      if matches!(mode, ExistingFile::Reject) && fs::symlink_metadata(path).is_ok() {
        bail!(already_exists(path));
      }
      if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
          .with_context(|| format!("failed to create parent directory for {}", path.display()))?;
      }
      let temporary = unique_temporary(path)?;
      let mut options = OpenOptions::new();
      options.write(true).create_new(true);
      #[cfg(unix)]
      {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
      }
      let file = options.open(&temporary)?;
      Ok(Self {
        path: path.to_owned(),
        temporary,
        file,
        mode,
        committed: false,
      })
    };
    open().with_context(|| format!("failed to write {}", path.display()))
  }

  pub fn write_all(
    &mut self,
    bytes: &[u8],
  ) -> Result<()> {
    self
      .file
      .write_all(bytes)
      .with_context(|| format!("failed to write {}", self.path.display()))
  }

  /// Move the finished file to its destination.
  pub fn commit(self) -> Result<()> {
    self.finish().map(|_| ())
  }

  /// [`Pending::commit`], answering false when the destination was already
  /// there and this writer was told to leave it alone.
  fn finish(mut self) -> Result<bool> {
    let result = self.place();
    // Placed, or left to `Drop` to remove.
    self.committed = result.is_ok();
    result.with_context(|| format!("failed to write {}", self.path.display()))
  }

  fn place(&self) -> Result<bool> {
    self.file.sync_all()?;
    if matches!(self.mode, ExistingFile::Replace) {
      replace_file(&self.temporary, &self.path)?;
    } else {
      match fs::hard_link(&self.temporary, &self.path) {
        Ok(()) => fs::remove_file(&self.temporary)?,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
          if matches!(self.mode, ExistingFile::Preserve) {
            fs::remove_file(&self.temporary)?;
            return Ok(false);
          }
          bail!(already_exists(&self.path))
        }
        Err(error) => return Err(error.into()),
      }
    }
    #[cfg(unix)]
    if let Some(parent) = self
      .path
      .parent()
      .filter(|parent| !parent.as_os_str().is_empty())
    {
      File::open(parent)?.sync_all()?;
    }
    Ok(true)
  }
}

impl Drop for Pending {
  fn drop(&mut self) {
    if !self.committed {
      // Best effort: the temporary may already be gone, and nothing can
      // be reported from here.
      let _ = fs::remove_file(&self.temporary);
    }
  }
}

fn already_exists(path: &Path) -> String {
  format!(
    "{} already exists. Pass --force to overwrite it",
    path.display()
  )
}

fn replace_file(
  source: &Path,
  destination: &Path,
) -> std::io::Result<()> {
  fs::rename(source, destination)
}

fn unique_temporary(path: &Path) -> Result<PathBuf> {
  let name = path
    .file_name()
    .and_then(|name| name.to_str())
    .unwrap_or("dopbase");
  for _ in 0..16 {
    let mut random = [0_u8; 12];
    getrandom::fill(&mut random)?;
    let suffix = random
      .iter()
      .map(|byte| format!("{byte:02x}"))
      .collect::<String>();
    let candidate = path.with_file_name(format!(".{name}.{suffix}.tmp"));
    if !candidate.exists() {
      return Ok(candidate);
    }
  }
  bail!("could not allocate a unique temporary file")
}

/// Creates the folder `path`, whose parent must exist, so that only the
/// current user can open it from the moment it exists. On Unix that is mode
/// 0700. On Windows it is a protected DACL for the user, SYSTEM and
/// Administrators, as in the user's own profile, that everything created
/// inside inherits. The user owns it even from an elevated prompt, where
/// new files would otherwise belong to Administrators.
pub fn create_dir(path: &Path) -> std::io::Result<()> {
  #[cfg(unix)]
  {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new().mode(0o700).create(path)
  }
  #[cfg(windows)]
  {
    windows::create_dir(path)
  }
}

/// Whether `path` is a folder the current user owns and nobody else can
/// open, as [`create_dir`] makes it. A symlink is not.
pub fn is_private_dir(path: &Path) -> std::io::Result<bool> {
  let metadata = fs::symlink_metadata(path)?;
  if !metadata.is_dir() {
    return Ok(false);
  }
  #[cfg(unix)]
  {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    Ok(
      metadata.uid() == nix::unistd::geteuid().as_raw()
        && metadata.permissions().mode() & 0o077 == 0,
    )
  }
  #[cfg(windows)]
  {
    windows::is_private_dir(path)
  }
}

#[cfg(windows)]
mod windows {
  use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr};
  use windows_sys::{
    Win32::{
      Foundation::{CloseHandle, HANDLE, LocalFree},
      Security::{
        Authorization::{
          ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
          GetNamedSecurityInfoW, SDDL_REVISION_1, SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, EqualSid, GetSecurityDescriptorControl, GetTokenInformation,
        OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED,
        SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
      },
      Storage::FileSystem::CreateDirectoryW,
      System::Threading::{GetCurrentProcess, OpenProcessToken},
    },
    core::PWSTR,
  };

  pub(super) fn create_dir(path: &Path) -> io::Result<()> {
    let sid = UserSid::current()?.text()?;
    let sddl =
      wide(format!("O:{sid}D:P(A;OICI;FA;;;{sid})(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)").as_ref());
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `sddl` ends with a NUL. On success `descriptor` points at a
    // buffer the system allocated, freed below.
    let converted = unsafe {
      ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl.as_ptr(),
        SDDL_REVISION_1,
        &mut descriptor,
        ptr::null_mut(),
      )
    };
    if converted == 0 {
      return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
      nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
      lpSecurityDescriptor: descriptor,
      bInheritHandle: 0,
    };
    let path = wide(path.as_os_str());
    // SAFETY: `path` ends with a NUL and `attributes` points at the
    // descriptor converted above, which lives until the free below.
    let created = unsafe { CreateDirectoryW(path.as_ptr(), &attributes) };
    let error = io::Error::last_os_error();
    // SAFETY: the conversion above allocated it, and nothing uses it after.
    unsafe { LocalFree(descriptor) };
    if created == 0 { Err(error) } else { Ok(()) }
  }

  pub(super) fn is_private_dir(path: &Path) -> io::Result<bool> {
    let user = UserSid::current()?;
    let path = wide(path.as_os_str());
    let mut owner: PSID = ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `path` ends with a NUL. On success `owner` points inside
    // `descriptor`, which the system allocated and is freed below.
    let status = unsafe {
      GetNamedSecurityInfoW(
        path.as_ptr(),
        SE_FILE_OBJECT,
        OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
        &mut owner,
        ptr::null_mut(),
        ptr::null_mut(),
        ptr::null_mut(),
        &mut descriptor,
      )
    };
    if status != 0 {
      return Err(io::Error::from_raw_os_error(
        i32::try_from(status).unwrap_or(i32::MAX),
      ));
    }
    let mut control = 0;
    let mut revision = 0;
    // SAFETY: `descriptor` came from the call above; `owner` and
    // `user.sid()` are valid SIDs while both buffers live.
    let private = unsafe {
      GetSecurityDescriptorControl(descriptor, &mut control, &mut revision) != 0
        && control & SE_DACL_PROTECTED != 0
        && EqualSid(owner, user.sid()) != 0
    };
    // SAFETY: the call above allocated it, and nothing uses it after.
    unsafe { LocalFree(descriptor) };
    Ok(private)
  }

  /// The current user's SID, held in the `TOKEN_USER` the token returns.
  /// `u64` keeps the buffer aligned for it.
  struct UserSid(Vec<u64>);

  impl UserSid {
    fn current() -> io::Result<Self> {
      let mut token: HANDLE = ptr::null_mut();
      // SAFETY: `GetCurrentProcess` returns a pseudo handle that needs no
      // closing. On success `token` is a handle closed below.
      if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
      }
      let mut length = 0;
      // SAFETY: with no buffer the call only writes the size it needs.
      unsafe { GetTokenInformation(token, TokenUser, ptr::null_mut(), 0, &mut length) };
      let words = usize::try_from(length)
        .map_err(io::Error::other)?
        .div_ceil(size_of::<u64>());
      let mut buffer = vec![0_u64; words];
      // SAFETY: `buffer` holds at least `length` bytes.
      let read = unsafe {
        GetTokenInformation(
          token,
          TokenUser,
          buffer.as_mut_ptr().cast(),
          length,
          &mut length,
        )
      };
      let error = io::Error::last_os_error();
      // SAFETY: `token` was opened above and nothing uses it after.
      unsafe { CloseHandle(token) };
      if read == 0 {
        return Err(error);
      }
      Ok(Self(buffer))
    }

    fn sid(&self) -> PSID {
      // SAFETY: `current` filled the buffer with a `TOKEN_USER`.
      unsafe { (*self.0.as_ptr().cast::<TOKEN_USER>()).User.Sid }
    }

    /// The SID as text, such as `S-1-5-21-…`, for an SDDL string.
    fn text(&self) -> io::Result<String> {
      let mut text: PWSTR = ptr::null_mut();
      // SAFETY: `sid` is valid while `self` lives. On success `text` is a
      // NUL-terminated string the system allocated, freed below.
      if unsafe { ConvertSidToStringSidW(self.sid(), &mut text) } == 0 {
        return Err(io::Error::last_os_error());
      }
      // SAFETY: `text` is NUL-terminated, so the count stops inside it.
      let value = unsafe {
        let length = (0..).take_while(|&index| *text.add(index) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(text, length))
      };
      // SAFETY: the conversion above allocated it, and nothing uses it after.
      unsafe { LocalFree(text.cast()) };
      Ok(value)
    }
  }

  fn wide(value: &std::ffi::OsStr) -> Vec<u16> {
    value.encode_wide().chain(Some(0)).collect()
  }
}
