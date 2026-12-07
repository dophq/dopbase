use app::utils::file_name::windows_keeps;

#[test]
fn device_names_are_refused_in_any_case_and_with_any_extension() {
  for name in [
    "CON",
    "nul",
    "Aux.pem",
    "NUL.tar.gz",
    "prn .txt",
    "COM1",
    "lpt9.key",
    "COM¹",
    "CONOUT$",
  ] {
    assert!(!windows_keeps(name), "{name}");
  }
}

#[test]
fn names_that_only_start_like_a_device_are_kept() {
  for name in [
    "console.pem",
    "CON1",
    "COM10",
    "nul_key",
    "LPT",
    "release.jks",
    "a.con",
  ] {
    assert!(windows_keeps(name), "{name}");
  }
}

#[test]
fn a_name_windows_would_trim_is_refused() {
  for name in ["key.pem.", "key.pem ", "."] {
    assert!(!windows_keeps(name), "{name:?}");
  }
}

#[test]
fn a_reserved_character_or_control_character_is_refused() {
  for name in [
    "key.pem:hidden",
    "a?b",
    "a*b",
    "a|b",
    "a<b",
    "a\"b",
    "a\tb",
    "",
  ] {
    assert!(!windows_keeps(name), "{name:?}");
  }
}
