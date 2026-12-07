//! Names Windows can't keep as an ordinary file.
//!
//! The rules take no platform input, so they are tested on every OS even
//! though only Windows applies them.

/// Device names Windows opens instead of a file of that name, in any case,
/// in any folder and with any extension: `nul.txt` is `NUL`. See
/// <https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file>.
const DEVICE_NAMES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];
const NUMBERED_DEVICES: [&str; 2] = ["COM", "LPT"];
const DEVICE_NUMBERS: [&str; 13] = [
  "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "¹", "²", "³",
];

/// Whether Windows stores `name` as a file with exactly that name. It
/// refuses `<>:"|?*` and control characters (`a.pem:x` is a hidden stream
/// of `a.pem`), drops a trailing `.` or space, and opens a device for the
/// names above.
pub fn windows_keeps(name: &str) -> bool {
  !name.is_empty()
    && !name
      .chars()
      .any(|character| character.is_control() || "<>:\"|?*".contains(character))
    && !name.ends_with(['.', ' '])
    && !is_device(name)
}

fn is_device(name: &str) -> bool {
  let stem = name.split('.').next().unwrap_or(name).trim_end_matches(' ');
  DEVICE_NAMES
    .iter()
    .any(|device| stem.eq_ignore_ascii_case(device))
    || NUMBERED_DEVICES.iter().any(|device| {
      stem
        .get(..device.len())
        .zip(stem.get(device.len()..))
        .is_some_and(|(head, number)| {
          head.eq_ignore_ascii_case(device) && DEVICE_NUMBERS.contains(&number)
        })
    })
}
