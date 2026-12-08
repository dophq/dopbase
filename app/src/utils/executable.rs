//! Finding a program by name the way `cmd` does on Windows, without the
//! current directory.
//!
//! Rust's `Command` only tries `<name>.exe`, so `npm`, which Node installs
//! as `npm.cmd`, is never found. These try every extension in `PATHEXT`.
//! Only absolute `PATH` entries are searched. `cmd` also looks in the
//! current directory, and an empty or relative entry would do the same, so
//! a `npm.cmd` planted in a cloned repository would run with the secrets.
//! `PATH` and `PATHEXT` are parameters so the rules can be tested on any
//! platform.

use std::{
  env,
  ffi::{OsStr, OsString},
  path::{Path, PathBuf},
};

/// What Windows uses when `PATHEXT` is unset.
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

/// The extensions `Command` can start. `cmd` opens other `PATHEXT` entries
/// such as `.js` or `.vbs` through their file association, which
/// `CreateProcess` doesn't, so they fail with error 193.
const STARTABLE: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];

/// `pathext` without the extensions `Command` can't start, in the same
/// order. Without this, a `tool.js` in an early `PATH` folder would hide the
/// `tool.exe` in a later one.
pub fn startable_pathext(pathext: Option<&OsStr>) -> OsString {
  let pathext = pathext.and_then(OsStr::to_str).unwrap_or(DEFAULT_PATHEXT);
  pathext
    .split(';')
    .filter(|extension| {
      STARTABLE
        .iter()
        .any(|startable| extension.eq_ignore_ascii_case(startable))
    })
    .collect::<Vec<_>>()
    .join(";")
    .into()
}

/// Each candidate with every `PATHEXT` extension appended, in order. A
/// candidate that already has an extension is kept as it is.
pub fn with_extensions(
  candidates: Vec<PathBuf>,
  pathext: Option<&OsStr>,
) -> Vec<PathBuf> {
  let pathext = pathext.and_then(OsStr::to_str).unwrap_or(DEFAULT_PATHEXT);
  candidates
    .into_iter()
    .flat_map(|candidate| {
      if candidate.extension().is_some() {
        return vec![candidate];
      }
      pathext
        .split(';')
        .filter(|extension| !extension.is_empty())
        .map(|extension| {
          let mut name = candidate.clone().into_os_string();
          name.push(extension);
          PathBuf::from(name)
        })
        .collect()
    })
    .collect()
}

/// The file a bare program name such as `npm` stands for: the first folder
/// on `path` that holds it with a `PATHEXT` extension, trying every
/// extension in one folder before the next. `None` for a name with an
/// extension or a folder, which `Command` resolves as it is, and for a
/// name found nowhere.
pub fn find_on_path(
  name: &str,
  path: Option<&OsStr>,
  pathext: Option<&OsStr>,
) -> Option<PathBuf> {
  let name = Path::new(name);
  if name.extension().is_some() || name.components().count() != 1 {
    return None;
  }
  let candidates = env::split_paths(path?)
    .filter(|folder| folder.is_absolute())
    .map(|folder| folder.join(name))
    .collect();
  with_extensions(candidates, pathext)
    .into_iter()
    .find(|candidate| candidate.is_file())
}
