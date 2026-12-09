import type { GenerateSpec } from "~/services/secrets.api";

/** A kind of value the server can generate, as the secret dialog offers it. */
export interface SecretKind {
  id: string;
  /** One line in the Kind select. */
  label: string;
  /** What the kind is for, shown under the select. */
  hint: string;
  generate: GenerateSpec;
}

const TOKEN: SecretKind = {
  id: "token",
  label: "Token · letters and digits, 43 characters",
  hint: "For session secrets, API tokens and passwords.",
  generate: { format: "base62", bytes: 32 },
};

/**
 * The kinds offered in the dialog, Token first as the default. The CLI help
 * for `secret set --generate` lists the same five, so keep them in step.
 */
export const SECRET_KINDS: readonly SecretKind[] = [
  TOKEN,
  {
    id: "url-safe-token",
    label: "URL-safe token · Base64URL, 43 characters",
    hint: "For tokens that travel in a URL.",
    generate: { format: "base64url", bytes: 32 },
  },
  {
    id: "hex",
    label: "Hex · 0–9 and a–f, 64 characters",
    hint: "For signing secrets that expect hex.",
    generate: { format: "hex", bytes: 32 },
  },
  {
    id: "aes-256",
    label: "AES-256 key · Base64, 44 characters",
    hint: "Decodes to a 32-byte key for AES-GCM.",
    generate: { format: "base64", bytes: 32 },
  },
  {
    id: "aes-128",
    label: "AES-128 key · Base64, 24 characters",
    hint: "Decodes to a 16-byte key for AES-GCM.",
    generate: { format: "base64", bytes: 16 },
  },
];

export const DEFAULT_SECRET_KIND = TOKEN.id;

/** The kind with this id, or Token for an id that isn't one. */
export function secretKind(id: string): SecretKind {
  return SECRET_KINDS.find((kind) => kind.id === id) ?? TOKEN;
}
