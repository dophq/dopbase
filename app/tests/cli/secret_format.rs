use app::{
  cli::secret_format::{ExportFormat, SecretFormat, parse, render},
  models::SecretInput,
};
use std::path::Path;

fn entries(values: &[(&str, &str)]) -> Vec<SecretInput> {
  values
    .iter()
    .map(|(key, value)| SecretInput {
      key: (*key).into(),
      value: (*value).into(),
    })
    .collect()
}

#[test]
fn infers_formats_and_preserves_dotenv_fallbacks() {
  for path in [".env", ".env.production", "secrets", "secrets.txt"] {
    assert_eq!(
      SecretFormat::for_input(Path::new(path), None).unwrap(),
      SecretFormat::Dotenv
    );
  }
  for path in ["secrets.json", "SECRETS.JSON"] {
    assert_eq!(
      SecretFormat::for_input(Path::new(path), None).unwrap(),
      SecretFormat::Json
    );
  }
  for path in ["secrets.yaml", "secrets.yml", "SECRETS.YML"] {
    assert_eq!(
      SecretFormat::for_input(Path::new(path), None).unwrap(),
      SecretFormat::Yaml
    );
  }
  for path in ["secrets.toml", "SECRETS.TOML"] {
    assert_eq!(
      SecretFormat::for_input(Path::new(path), None).unwrap(),
      SecretFormat::Toml
    );
  }
}

#[test]
fn stdin_requires_an_explicit_format() {
  assert!(
    SecretFormat::for_input(Path::new("-"), None)
      .unwrap_err()
      .to_string()
      .contains("--format")
  );
  assert_eq!(
    SecretFormat::for_input(Path::new("-"), Some(SecretFormat::Json)).unwrap(),
    SecretFormat::Json
  );
}

#[test]
fn explicit_format_overrides_the_extension() {
  assert_eq!(
    SecretFormat::for_input(Path::new("secrets.json"), Some(SecretFormat::Yaml)).unwrap(),
    SecretFormat::Yaml
  );
  assert_eq!(
    ExportFormat::for_output(Some(Path::new("secrets.yaml")), Some(ExportFormat::Json)),
    ExportFormat::Json
  );
  assert_eq!(
    ExportFormat::for_output(Some(Path::new("secrets.json")), None),
    ExportFormat::Json
  );
  assert_eq!(
    ExportFormat::for_output(Some(Path::new("SECRETS.TOML")), None),
    ExportFormat::Toml
  );
  assert_eq!(
    ExportFormat::for_output(Some(Path::new(".env.production")), None),
    ExportFormat::Dotenv
  );
  assert_eq!(ExportFormat::for_output(None, None), ExportFormat::Dotenv);
}

#[test]
fn a_sh_filename_still_exports_dotenv() {
  assert_eq!(
    ExportFormat::for_output(Some(Path::new("secrets.sh")), None),
    ExportFormat::Dotenv
  );
}

#[test]
fn parses_all_supported_formats() {
  for (text, format) in [
    ("A=one\nB=\"two three\"\n", SecretFormat::Dotenv),
    (r#"{"A":"one","B":"two three"}"#, SecretFormat::Json),
    ("A: one\nB: \"two three\"\n", SecretFormat::Yaml),
    ("A = \"one\"\nB = \"two three\"\n", SecretFormat::Toml),
  ] {
    let parsed = parse(text, format).unwrap();
    assert_eq!(
      parsed
        .iter()
        .map(|entry| (entry.key.as_str(), entry.value.as_str()))
        .collect::<Vec<_>>(),
      [("A", "one"), ("B", "two three")]
    );
  }
}

#[test]
fn rejects_inputs_without_entries() {
  for (text, format) in [
    ("\n", SecretFormat::Dotenv),
    ("# comment\n", SecretFormat::Dotenv),
    ("{}", SecretFormat::Json),
    ("{}\n", SecretFormat::Yaml),
    ("# comment\n", SecretFormat::Toml),
  ] {
    assert!(
      parse(text, format)
        .unwrap_err()
        .to_string()
        .contains("no secret entries")
    );
  }
}

#[test]
fn rejects_duplicate_keys() {
  for (text, format) in [
    (r#"{"A":"first","A":"second"}"#, SecretFormat::Json),
    ("A: first\nA: second\n", SecretFormat::Yaml),
    ("A = \"first\"\nA = \"second\"\n", SecretFormat::Toml),
  ] {
    let message = format!("{:#}", parse(text, format).unwrap_err());
    if format != SecretFormat::Toml {
      assert!(message.contains("A"), "{message}");
    }
    assert!(message.contains("duplicate"), "{message}");
    assert!(!message.contains("first"), "{message}");
    assert!(!message.contains("second"), "{message}");
  }
}

#[test]
fn rejects_empty_keys_and_non_string_values_without_exposing_values() {
  for (text, format, key, kind) in [
    ("=marker\n", SecretFormat::Dotenv, "", "empty"),
    (r#"{"":"marker"}"#, SecretFormat::Json, "", "empty"),
    (r#"{"PORT":8840}"#, SecretFormat::Json, "PORT", "number"),
    (r#"{"RATIO":1.5}"#, SecretFormat::Json, "RATIO", "number"),
    ("PORT: 8840\n", SecretFormat::Yaml, "PORT", "number"),
    ("ENABLED: true\n", SecretFormat::Yaml, "ENABLED", "boolean"),
    (
      "NESTED:\n  TOKEN: marker\n",
      SecretFormat::Yaml,
      "NESTED",
      "object",
    ),
    ("ITEMS:\n  - marker\n", SecretFormat::Yaml, "ITEMS", "array"),
    ("NOTHING: null\n", SecretFormat::Yaml, "NOTHING", "null"),
    (r#""" = "marker""#, SecretFormat::Toml, "", "empty"),
    ("PORT = 8840\n", SecretFormat::Toml, "PORT", "number"),
    ("ENABLED = true\n", SecretFormat::Toml, "ENABLED", "boolean"),
    (
      "NESTED = { TOKEN = \"marker\" }\n",
      SecretFormat::Toml,
      "NESTED",
      "object",
    ),
    (
      "NESTED.TOKEN = \"marker\"\n",
      SecretFormat::Toml,
      "NESTED",
      "object",
    ),
    (
      "ITEMS = [\"marker\"]\n",
      SecretFormat::Toml,
      "ITEMS",
      "array",
    ),
    (
      "CREATED_AT = 1979-05-27T07:32:00Z\n",
      SecretFormat::Toml,
      "CREATED_AT",
      "object",
    ),
  ] {
    let message = format!("{:#}", parse(text, format).unwrap_err());
    if !key.is_empty() {
      assert!(message.contains(key), "{message}");
    }
    assert!(message.contains(kind), "{message}");
    assert!(!message.contains("marker"), "{message}");
  }
}

#[test]
fn rejects_multiple_yaml_documents() {
  assert!(parse("A: one\n---\nB: two\n", SecretFormat::Yaml).is_err());
}

#[test]
fn renders_sorted_deterministic_output() {
  let values = entries(&[("Z_KEY", "last"), ("A_KEY", "true"), ("M_KEY", "two words")]);
  assert_eq!(
    render(&values, ExportFormat::Dotenv).unwrap(),
    "A_KEY=true\nM_KEY=\"two words\"\nZ_KEY=last\n"
  );
  assert_eq!(
    render(&values, ExportFormat::Json).unwrap(),
    "{\n  \"A_KEY\": \"true\",\n  \"M_KEY\": \"two words\",\n  \"Z_KEY\": \"last\"\n}\n"
  );
  let yaml = render(&values, ExportFormat::Yaml).unwrap();
  assert!(yaml.ends_with('\n'));
  assert!(yaml.find("A_KEY:").unwrap() < yaml.find("M_KEY:").unwrap());
  assert!(yaml.find("M_KEY:").unwrap() < yaml.find("Z_KEY:").unwrap());
  let reparsed = parse(&yaml, SecretFormat::Yaml).unwrap();
  assert_eq!(
    reparsed
      .iter()
      .map(|entry| (entry.key.as_str(), entry.value.as_str()))
      .collect::<Vec<_>>(),
    [("A_KEY", "true"), ("M_KEY", "two words"), ("Z_KEY", "last")]
  );
  let toml = render(&values, ExportFormat::Toml).unwrap();
  assert!(toml.ends_with('\n'));
  assert!(toml.contains("A_KEY = \"true\""));
  assert!(toml.find("A_KEY").unwrap() < toml.find("M_KEY").unwrap());
  assert!(toml.find("M_KEY").unwrap() < toml.find("Z_KEY").unwrap());
  let reparsed = parse(&toml, SecretFormat::Toml).unwrap();
  assert_eq!(
    reparsed
      .iter()
      .map(|entry| (entry.key.as_str(), entry.value.as_str()))
      .collect::<Vec<_>>(),
    [("A_KEY", "true"), ("M_KEY", "two words"), ("Z_KEY", "last")]
  );
}

#[test]
fn toml_round_trips_escaped_string_values() {
  let values = entries(&[
    ("BACKSLASH", r"C:\workspace"),
    ("MULTILINE", "first\nsecond"),
    ("QUOTED", "say \"hello\""),
    ("UNICODE", "你好"),
  ]);
  let rendered = render(&values, ExportFormat::Toml).unwrap();
  let reparsed = parse(&rendered, SecretFormat::Toml).unwrap();
  assert_eq!(
    reparsed
      .iter()
      .map(|entry| (entry.key.as_str(), entry.value.as_str()))
      .collect::<Vec<_>>(),
    values
      .iter()
      .map(|entry| (entry.key.as_str(), entry.value.as_str()))
      .collect::<Vec<_>>()
  );
}

#[test]
fn renders_docker_values_without_quotes_or_interpolation() {
  let values = entries(&[
    ("TRAILING", "value "),
    ("UNICODE", "你好"),
    ("QUOTED", "say \"hello\""),
    ("HASH", "#fragment"),
    ("EMPTY", ""),
    ("DOLLAR", "$HOME"),
    ("DB_HOST", "YOUR VALUE HAS SPACE"),
    ("BACKSLASH", r"C:\workspace"),
    ("APP_SECRET", "==aHR0cHM6Ly9kb3BiYXNlLmNvbS8"),
    ("LEADING", " value"),
  ]);
  assert_eq!(
    render(&values, ExportFormat::Docker).unwrap(),
    concat!(
      "APP_SECRET===aHR0cHM6Ly9kb3BiYXNlLmNvbS8\n",
      "BACKSLASH=C:\\workspace\n",
      "DB_HOST=YOUR VALUE HAS SPACE\n",
      "DOLLAR=$HOME\n",
      "EMPTY=\n",
      "HASH=#fragment\n",
      "LEADING= value\n",
      "QUOTED=say \"hello\"\n",
      "TRAILING=value \n",
      "UNICODE=你好\n",
    )
  );
}

#[test]
fn rejects_values_docker_cannot_represent_without_exposing_them() {
  for value in ["private\nmarker", "private\rmarker", "private\0marker"] {
    let message = render(&entries(&[("SECRET_KEY", value)]), ExportFormat::Docker)
      .unwrap_err()
      .to_string();
    assert!(message.contains("SECRET_KEY"), "{message}");
    assert!(!message.contains("private"), "{message}");
    assert!(!message.contains("marker"), "{message}");
  }

  let accepted = "x".repeat(65_533);
  assert!(render(&entries(&[("A", accepted.as_str())]), ExportFormat::Docker).is_ok());

  let oversized = "private".repeat(9_363);
  let message = render(
    &entries(&[("SECRET_KEY", oversized.as_str())]),
    ExportFormat::Docker,
  )
  .unwrap_err()
  .to_string();
  assert!(message.contains("SECRET_KEY"), "{message}");
  assert!(!message.contains("private"), "{message}");
}

#[test]
fn renders_shell_values_that_source_back_exactly_as_stored() {
  let values = [
    ("DOLLAR", "p@ss$word"),
    ("BACKTICK", "ran `echo INJECTED >&2`"),
    ("QUOTE", "it's"),
    ("BACKSLASH", r"C:\workspace"),
    ("MULTILINE", "line one\nline two"),
    ("EMPTY", ""),
  ];
  let rendered = render(&entries(&values), ExportFormat::Shell).unwrap();
  assert_eq!(
    rendered,
    concat!(
      "export BACKSLASH='C:\\workspace'\n",
      "export BACKTICK='ran `echo INJECTED >&2`'\n",
      "export DOLLAR='p@ss$word'\n",
      "export EMPTY=''\n",
      "export MULTILINE='line one\nline two'\n",
      "export QUOTE='it'\\''s'\n",
    )
  );

  #[cfg(unix)]
  {
    let script = format!(
      "{rendered}for key in {}; do eval \"printf '%s\\\\0' \\\"\\${{$key}}\\\"\"; done",
      values.map(|(key, _)| key).join(" ")
    );
    let output = std::process::Command::new("sh")
      .args(["-c", &script])
      .output()
      .unwrap();
    assert!(output.stderr.is_empty(), "{output:?}");
    let sourced: Vec<&str> = std::str::from_utf8(&output.stdout)
      .unwrap()
      .split_terminator('\0')
      .collect();
    assert_eq!(sourced, values.map(|(_, value)| value));
  }
}

#[test]
fn rejects_values_the_shell_format_cannot_hold_without_exposing_them() {
  let message = render(
    &entries(&[("SECRET_KEY", "private\0marker")]),
    ExportFormat::Shell,
  )
  .unwrap_err()
  .to_string();
  assert!(message.contains("SECRET_KEY"), "{message}");
  assert!(!message.contains("private"), "{message}");

  let message = render(
    &entries(&[("BAD-NAME", "private-marker")]),
    ExportFormat::Shell,
  )
  .unwrap_err()
  .to_string();
  assert!(message.contains("BAD-NAME"), "{message}");
  assert!(!message.contains("private"), "{message}");
}

#[test]
fn rejects_a_json_document_that_is_not_a_mapping() {
  let message = format!(
    "{:#}",
    parse(r#"["A=marker"]"#, SecretFormat::Json).unwrap_err()
  );
  assert!(message.contains("flat mapping"), "{message}");
  assert!(!message.contains("marker"), "{message}");
}

#[test]
fn toml_output_without_secrets_still_ends_with_a_line_break() {
  assert_eq!(render(&[], ExportFormat::Toml).unwrap(), "\n");
}
