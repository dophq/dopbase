import type { GenerateSpec } from "~/services/secrets.api";

/** A kind of value to generate, as the secret dialog and the editor offer it. */
export interface SecretKind {
  id: string;
  /** One line in the Kind select. */
  label: string;
  /**
   * What sets the kind apart and when to pick it, for the note under the
   * select. With the note's closing sentence it must fit two lines.
   */
  about: string;
  generate: GenerateSpec;
}

const TOKEN: SecretKind = {
  id: "token",
  label: "Token · letters and digits, 43 characters",
  about:
    "Letters and digits only, so it works anywhere. Use it for session and JWT secrets, API tokens and passwords.",
  generate: { format: "base62", bytes: 32 },
};

/**
 * The kinds offered in the dialog. Token is listed first and is the default
 * (DEFAULT_SECRET_KIND). The same five appear in the CLI help for
 * `secret set --generate` (app/src/cli/commands/secret/args.rs) and in the
 * generated values table in docs/guide/projects-environments-secrets.md;
 * keep all three in step. ui/src/utils/generate-value.ts makes them in the
 * browser for the `.env` editor.
 */
export const SECRET_KINDS: readonly SecretKind[] = [
  TOKEN,
  {
    id: "url-safe-token",
    label: "URL-safe token · Base64URL, 43 characters",
    about:
      "As strong as Token, with - and _ added. Use it when a library asks for base64url.",
    generate: { format: "base64url", bytes: 32 },
  },
  {
    id: "hex",
    label: "Hex · 0–9 and a–f, 64 characters",
    about:
      "Only 0–9 and a–f. Use it when a service expects a hex string, like many webhook signing secrets.",
    generate: { format: "hex", bytes: 32 },
  },
  {
    id: "aes-256",
    label: "AES-256 key · Base64, 44 characters",
    about:
      "A 32-byte encryption key for AES-256-GCM, written in Base64. Decode it before use; it isn't a password.",
    generate: { format: "base64", bytes: 32 },
  },
  {
    id: "aes-128",
    label: "AES-128 key · Base64, 24 characters",
    about:
      "A 16-byte key for AES-128-GCM, written in Base64. Use it only when a system needs 128-bit keys.",
    generate: { format: "base64", bytes: 16 },
  },
];

export const DEFAULT_SECRET_KIND = TOKEN.id;

/** The kind with this id, or Token for an id that isn't one. */
export function secretKind(id: string): SecretKind {
  return SECRET_KINDS.find((kind) => kind.id === id) ?? TOKEN;
}
