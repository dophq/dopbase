/// Whether `chmod` can lock this process out of a folder. Some tests lock
/// a folder to make the server fail; root ignores file permissions, so
/// under root (the Docker test image) those tests have nothing to check.
#[cfg(unix)]
pub fn enforced() -> bool {
  use std::os::unix::fs::PermissionsExt;
  let probe = tempfile::TempDir::new().unwrap();
  std::fs::set_permissions(probe.path(), std::fs::Permissions::from_mode(0o500)).unwrap();
  let blocked = std::fs::write(probe.path().join("probe"), "").is_err();
  std::fs::set_permissions(probe.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
  if !blocked {
    eprintln!("skipped: file permissions are not enforced for this user");
  }
  blocked
}
