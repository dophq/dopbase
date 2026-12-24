use crate::constants::tokens::ENVIRONMENT_ID_PREFIX;

pub const LAST_ENVIRONMENT_NUMBER: u32 = 999_999;
const ENVIRONMENT_NUMBER_COUNT: u64 = LAST_ENVIRONMENT_NUMBER as u64;

pub fn from_number(number: u32) -> String {
  format!("{ENVIRONMENT_ID_PREFIX}{number:06}")
}

pub fn environment_id() -> anyhow::Result<String> {
  let sample_space = u32::MAX as u64 + 1;
  let unbiased_limit = sample_space - sample_space % ENVIRONMENT_NUMBER_COUNT;
  loop {
    let mut bytes = [0_u8; 4];
    getrandom::fill(&mut bytes)?;
    let value = u32::from_le_bytes(bytes) as u64;
    if value < unbiased_limit {
      return Ok(from_number((value % ENVIRONMENT_NUMBER_COUNT + 1) as u32));
    }
  }
}

/// How a generated secret value is written out.
#[derive(
  Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize, utoipa::ToSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum GenerateFormat {
  /// Letters and digits only.
  Base62,
  /// `0-9` and `a-f`, two characters per byte.
  Hex,
  /// Standard Base64 with `=` padding.
  Base64,
  /// URL-safe Base64 without padding.
  Base64url,
}

impl GenerateFormat {
  pub const ALL: [Self; 4] = [Self::Base62, Self::Hex, Self::Base64, Self::Base64url];

  /// The name the API and `--generate` use, the same as its serde name.
  pub const fn as_str(self) -> &'static str {
    match self {
      Self::Base62 => "base62",
      Self::Hex => "hex",
      Self::Base64 => "base64",
      Self::Base64url => "base64url",
    }
  }
}

/// The range a caller may ask for, in bytes of entropy. 16 bytes is the
/// smallest key AES takes; 1024 keeps every format under the 64 KiB value
/// limit with room to spare.
pub const GENERATE_BYTES: std::ops::RangeInclusive<u32> = 16..=1024;
pub const DEFAULT_GENERATE_BYTES: u32 = 32;

const BASE62: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

/// A random value holding `bytes` bytes of entropy, written in `format`.
/// None of the alphabets has `$`, so a generated value never reads as a
/// `${KEY}` reference. A size outside [`GENERATE_BYTES`] is refused here
/// too, so no caller can make it allocate up to 4 GiB.
/// The admin UI makes the same values: change `ui/src/utils/generate-value.ts` too.
pub fn secret_value(
  format: GenerateFormat,
  bytes: u32,
) -> anyhow::Result<String> {
  use base64::engine::{Engine as _, general_purpose};
  anyhow::ensure!(
    GENERATE_BYTES.contains(&bytes),
    "generated values hold {} to {} bytes, not {bytes}",
    GENERATE_BYTES.start(),
    GENERATE_BYTES.end()
  );
  let length = usize::try_from(bytes)?;
  let random = || -> anyhow::Result<Vec<u8>> {
    let mut random = vec![0_u8; length];
    getrandom::fill(&mut random)?;
    Ok(random)
  };
  Ok(match format {
    GenerateFormat::Base62 => base62(length)?,
    GenerateFormat::Hex => hex::encode(random()?),
    GenerateFormat::Base64 => general_purpose::STANDARD.encode(random()?),
    GenerateFormat::Base64url => general_purpose::URL_SAFE_NO_PAD.encode(random()?),
  })
}

/// Enough Base62 characters to hold `bytes` bytes of entropy, each picked
/// uniformly. A random byte maps to a character only below 248, the largest
/// multiple of 62 under 256, so no character comes up more often.
fn base62(bytes: usize) -> anyhow::Result<String> {
  const LIMIT: u8 = 248;
  let bits = (bytes * 8) as f64;
  let length = (bits / 62_f64.log2()).ceil() as usize;
  let mut value = String::with_capacity(length);
  let mut pool = [0_u8; 64];
  while value.len() < length {
    getrandom::fill(&mut pool)?;
    for byte in pool.into_iter().filter(|byte| *byte < LIMIT) {
      if value.len() == length {
        break;
      }
      value.push(char::from(BASE62[usize::from(byte % 62)]));
    }
  }
  Ok(value)
}
