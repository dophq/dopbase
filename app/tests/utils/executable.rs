use app::utils::executable::{find_on_path, startable_pathext};
use std::{env, ffi::OsString, fs, path::Path};
use tempfile::TempDir;

fn path_of(folders: &[&Path]) -> OsString {
  env::join_paths(folders).unwrap()
}

#[test]
fn a_bare_name_is_found_folder_by_folder_with_each_extension() {
  let first = TempDir::new().unwrap();
  let second = TempDir::new().unwrap();
  // An extensionless file is not a program on Windows, and the first
  // folder wins over a better extension in a later one.
  fs::write(first.path().join("tool"), "").unwrap();
  fs::write(first.path().join("tool.cmd"), "").unwrap();
  fs::write(second.path().join("tool.exe"), "").unwrap();
  let path = path_of(&[first.path(), second.path()]);

  let found = find_on_path("tool", Some(&path), Some(".exe;.cmd".as_ref()));

  assert_eq!(found, Some(first.path().join("tool.cmd")));
}

#[test]
fn an_unset_pathext_uses_the_windows_default() {
  let folder = TempDir::new().unwrap();
  fs::write(folder.path().join("npm.CMD"), "").unwrap();
  let path = path_of(&[folder.path()]);

  assert_eq!(
    find_on_path("npm", Some(&path), None),
    Some(folder.path().join("npm.CMD"))
  );
}

#[test]
fn a_name_with_an_extension_or_a_folder_is_left_to_command() {
  let folder = TempDir::new().unwrap();
  fs::create_dir(folder.path().join("bin")).unwrap();
  fs::write(folder.path().join("tool.cmd"), "").unwrap();
  fs::write(folder.path().join("bin").join("tool.cmd"), "").unwrap();
  let path = path_of(&[folder.path()]);
  let pathext = Some(".cmd".as_ref());

  assert_eq!(find_on_path("tool.cmd", Some(&path), pathext), None);
  assert_eq!(find_on_path("bin/tool", Some(&path), pathext), None);
  assert_eq!(find_on_path("missing", Some(&path), pathext), None);
}

// Integration tests run with the package root as the current directory, so
// `Cargo.toml` and `tests/utils/main.rs` sit where a relative entry would
// find them.
#[test]
fn an_empty_path_entry_does_not_search_the_current_directory() {
  let folder = TempDir::new().unwrap();
  let path = env::join_paths([Path::new(""), folder.path()]).unwrap();

  assert_eq!(
    find_on_path("Cargo", Some(&path), Some(".toml".as_ref())),
    None
  );
}

#[test]
fn a_relative_path_entry_is_skipped() {
  let path = OsString::from("tests/utils");

  assert_eq!(
    find_on_path("main", Some(&path), Some(".rs".as_ref())),
    None
  );
}

#[test]
fn a_script_extension_command_cannot_start_doesnt_hide_a_later_exe() {
  let first = TempDir::new().unwrap();
  let second = TempDir::new().unwrap();
  fs::write(first.path().join("tool.JS"), "").unwrap();
  fs::write(second.path().join("tool.EXE"), "").unwrap();
  let path = path_of(&[first.path(), second.path()]);
  let pathext = startable_pathext(Some(".COM;.EXE;.JS;.vbs;.Cmd;.BAT".as_ref()));

  assert_eq!(pathext, ".COM;.EXE;.Cmd;.BAT");
  assert_eq!(
    find_on_path("tool", Some(&path), Some(&pathext)),
    Some(second.path().join("tool.EXE"))
  );
}
