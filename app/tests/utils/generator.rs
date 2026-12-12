use app::utils::generator::{environment_id, from_number};

#[test]
fn environment_ids_are_zero_padded_to_six_digits() {
  assert_eq!(from_number(1), "env_000001");
  assert_eq!(from_number(9_999), "env_009999");
  assert_eq!(from_number(10_000), "env_010000");
  assert_eq!(from_number(99_999), "env_099999");
  assert_eq!(from_number(100_000), "env_100000");
  assert_eq!(from_number(999_999), "env_999999");
}

#[test]
fn generated_environment_ids_stay_in_the_supported_range() {
  for _ in 0..100 {
    let id = environment_id().unwrap();
    assert_eq!(id.len(), 10);
    assert!(id.starts_with("env_"));
    let number = id[4..].parse::<u32>().unwrap();
    assert!((1..=999_999).contains(&number));
  }
}

mod secret_values {
  use app::utils::generator::{GenerateFormat, secret_value};
  use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
  };

  fn is_base62(value: &str) -> bool {
    value.bytes().all(|byte| byte.is_ascii_alphanumeric())
  }

  #[test]
  fn base62_holds_the_asked_entropy_in_letters_and_digits() {
    for (bytes, length) in [(16, 22), (32, 43), (64, 86), (1024, 1376)] {
      let value = secret_value(GenerateFormat::Base62, bytes).unwrap();
      assert_eq!(value.len(), length, "{bytes} bytes");
      assert!(is_base62(&value), "{value}");
    }
  }

  #[test]
  fn hex_and_base64_decode_back_to_the_asked_number_of_bytes() {
    for bytes in [16_u32, 32, 1024] {
      let size = bytes as usize;
      let hex_value = secret_value(GenerateFormat::Hex, bytes).unwrap();
      assert_eq!(hex::decode(&hex_value).unwrap().len(), size);
      assert_eq!(hex_value, hex_value.to_ascii_lowercase());
      let padded = secret_value(GenerateFormat::Base64, bytes).unwrap();
      assert_eq!(STANDARD.decode(&padded).unwrap().len(), size);
      let url = secret_value(GenerateFormat::Base64url, bytes).unwrap();
      assert_eq!(URL_SAFE_NO_PAD.decode(&url).unwrap().len(), size);
      assert!(!url.contains(['+', '/', '=']), "{url}");
    }
  }

  #[test]
  fn aes_presets_have_the_documented_lengths() {
    assert_eq!(secret_value(GenerateFormat::Base64, 32).unwrap().len(), 44);
    assert_eq!(secret_value(GenerateFormat::Base64, 16).unwrap().len(), 24);
    assert_eq!(
      secret_value(GenerateFormat::Base64url, 32).unwrap().len(),
      43
    );
    assert_eq!(secret_value(GenerateFormat::Hex, 32).unwrap().len(), 64);
  }

  #[test]
  fn format_names_match_what_the_api_reads() {
    for format in GenerateFormat::ALL {
      assert_eq!(
        serde_json::to_value(format).unwrap(),
        serde_json::json!(format.as_str())
      );
    }
  }

  #[test]
  fn sizes_outside_the_range_are_refused() {
    for bytes in [15, 1025, u32::MAX] {
      let error = secret_value(GenerateFormat::Hex, bytes).unwrap_err();
      assert_eq!(
        error.to_string(),
        format!("generated values hold 16 to 1024 bytes, not {bytes}")
      );
    }
  }

  #[test]
  fn two_values_are_never_the_same() {
    for format in [
      GenerateFormat::Base62,
      GenerateFormat::Hex,
      GenerateFormat::Base64,
      GenerateFormat::Base64url,
    ] {
      assert_ne!(
        secret_value(format, 16).unwrap(),
        secret_value(format, 16).unwrap()
      );
    }
  }

  #[test]
  fn base62_uses_every_character_about_equally() {
    let mut counts = [0_u32; 128];
    for _ in 0..400 {
      for byte in secret_value(GenerateFormat::Base62, 1024).unwrap().bytes() {
        counts[usize::from(byte)] += 1;
      }
    }
    let used: Vec<u32> = counts.into_iter().filter(|count| *count > 0).collect();
    assert_eq!(used.len(), 62);
    // 550,400 characters over 62 symbols is about 8,877 each. A modulo bias
    // toward the first symbols would push the spread past 10%.
    let (low, high) = (used.iter().min().unwrap(), used.iter().max().unwrap());
    assert!(f64::from(*high) / f64::from(*low) < 1.1, "{low}..{high}");
  }
}
