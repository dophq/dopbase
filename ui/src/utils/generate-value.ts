import type { GenerateSpec } from "~/services/secrets.api";

const DIGITS = "0123456789";
const UPPER = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const LOWER = "abcdefghijklmnopqrstuvwxyz";
const BASE62 = DIGITS + UPPER + LOWER;

/** None of these needs quotes in a `.env` line or escaping in a URL. */
export const PASSWORD_SYMBOLS = "-_.~!*";

export const PASSWORD_LENGTH = { min: 16, max: 128, default: 32 } as const;

function randomBytes(count: number): Uint8Array {
  return crypto.getRandomValues(new Uint8Array(count));
}

/**
 * Picks characters evenly. A byte past the last full multiple of the
 * alphabet's size is redrawn: kept, it would favour the first characters.
 */
function pick(alphabet: string, length: number): string {
  const limit = 256 - (256 % alphabet.length);
  let value = "";
  while (value.length < length)
    for (const byte of randomBytes(64))
      if (byte < limit && value.length < length)
        value += alphabet.charAt(byte % alphabet.length);
  return value;
}

/**
 * A random password. It is redrawn until every character type is in it,
 * because some services refuse a password that misses one. Throws when
 * `length` is too short to hold one of each.
 */
export function generatePassword(length: number, symbols: boolean): string {
  const types = [DIGITS, UPPER, LOWER, ...(symbols ? [PASSWORD_SYMBOLS] : [])];
  if (length < types.length)
    throw new RangeError(`A password needs ${types.length} characters.`);
  for (;;) {
    const value = pick(types.join(""), length);
    if (types.every((type) => [...value].some((char) => type.includes(char))))
      return value;
  }
}

/** The same formats and sizes as `secret_value` in app/src/utils/generator.rs. */
export function generateValue({ format, bytes }: GenerateSpec): string {
  if (format === "base62")
    return pick(BASE62, Math.ceil((bytes * 8) / Math.log2(62)));
  const random = randomBytes(bytes);
  if (format === "hex")
    return Array.from(random, (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join("");
  const base64 = btoa(String.fromCharCode(...random));
  return format === "base64"
    ? base64
    : base64.replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

/** The openssl command that makes the same kind of value, if there is one. */
export function opensslCommand({ format, bytes }: GenerateSpec): string | null {
  return format === "hex" || format === "base64"
    ? `openssl rand -${format} ${bytes}`
    : null;
}
