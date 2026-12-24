/**
 * Secret references in the browser: finds `${KEY}` and `${KEY:-fallback}`
 * in text so the Value field and the `.env` editor can colour them,
 * suggest keys and point at names that match no secret.
 *
 * The server does the resolving. This file follows the same strict grammar
 * (`app/src/modules/secrets/references.rs`), checked against the same
 * cases in `./secret-reference-grammar.json`, which the Rust tests read too:
 * `${`, a key (a letter or `_`, then letters, digits or `_`, at most 128
 * characters), then `}`, or `:-`, a fallback with no `}`, and `}`.
 */

import type { UnfilledReference } from "~/services/secrets.api";

const MAX_KEY_LENGTH = 128;
const KEY_CHAR = /[A-Za-z0-9_]/;

/** A reference found in text, with where it sits. */
export interface SecretReference {
  /** Index of the `$`. */
  start: number;
  /** Index just past the `}`. */
  end: number;
  key: string;
  /** The text after `:-`, or null without one. */
  fallback: string | null;
  /** The reference as written, `$` to `}`. */
  raw: string;
}

function referenceAt(text: string, start: number): SecretReference | null {
  let index = start + 2;
  while (index < text.length && KEY_CHAR.test(text[index] ?? "")) index++;
  const key = text.slice(start + 2, index);
  if (key === "" || key.length > MAX_KEY_LENGTH || /^[0-9]/.test(key))
    return null;
  let fallback: string | null = null;
  if (text[index] === "}") {
    index += 1;
  } else if (text.startsWith(":-", index)) {
    const close = text.indexOf("}", index + 2);
    if (close === -1) return null;
    fallback = text.slice(index + 2, close);
    index = close + 1;
  } else {
    return null;
  }
  return { start, end: index, key, fallback, raw: text.slice(start, index) };
}

/** Every reference in `text`, in order. */
export function scanReferences(text: string): SecretReference[] {
  const found: SecretReference[] = [];
  let cursor = 0;
  for (;;) {
    const start = text.indexOf("${", cursor);
    if (start === -1) return found;
    const reference = referenceAt(text, start);
    if (reference) {
      found.push(reference);
      cursor = reference.end;
    } else {
      cursor = start + 1;
    }
  }
}

/** How a piece of text shows. */
export type ReferenceSegmentKind =
  /** Plain text, or a `${NAME}` that matches no secret. */
  | "text"
  /** A reference the server fills in: the key exists, or it has a fallback. */
  | "reference";

export interface ReferenceSegment {
  text: string;
  kind: ReferenceSegmentKind;
}

/**
 * Splits `text` into plain text and the references that resolve against
 * `keys`. A reference with a fallback always resolves, to the key or to
 * the fallback. Joining the segments gives `text` back.
 */
export function referenceSegments(
  text: string,
  keys: ReadonlySet<string>,
): ReferenceSegment[] {
  const segments: ReferenceSegment[] = [];
  let at = 0;
  for (const reference of scanReferences(text)) {
    if (reference.fallback === null && !keys.has(reference.key)) continue;
    if (reference.start > at)
      segments.push({ text: text.slice(at, reference.start), kind: "text" });
    segments.push({ text: reference.raw, kind: "reference" });
    at = reference.end;
  }
  if (at < text.length) segments.push({ text: text.slice(at), kind: "text" });
  return segments;
}

/**
 * `segments` cut in two at `index`, a position in their joined text, so a
 * marker can sit at the caret without changing how anything is coloured.
 */
export function splitSegmentsAt(
  segments: readonly ReferenceSegment[],
  index: number,
): { before: ReferenceSegment[]; after: ReferenceSegment[] } {
  const before: ReferenceSegment[] = [];
  const after: ReferenceSegment[] = [];
  let at = 0;
  for (const segment of segments) {
    const end = at + segment.text.length;
    if (end <= index) before.push(segment);
    else if (at >= index) after.push(segment);
    else {
      before.push({ ...segment, text: segment.text.slice(0, index - at) });
      after.push({ ...segment, text: segment.text.slice(index - at) });
    }
    at = end;
  }
  return { before, after };
}

/**
 * Names in `text` written as `${NAME}`, without a fallback, that match no
 * key. Each name once, in the order they first appear.
 */
export function unknownReferences(
  text: string,
  keys: ReadonlySet<string>,
): string[] {
  const names = new Set<string>();
  for (const reference of scanReferences(text)) {
    if (reference.fallback === null && !keys.has(reference.key))
      names.add(reference.key);
  }
  return [...names];
}

/**
 * The unfinished `${PARTIAL` just before `caret`, for suggestions: where
 * its `$` is and what was typed after `${`.
 */
export function openReferenceAt(
  text: string,
  caret: number,
): { from: number; typed: string } | null {
  let index = caret;
  while (index > 0 && KEY_CHAR.test(text[index - 1] ?? "")) index--;
  if (text.slice(index - 2, index) !== "${") return null;
  const typed = text.slice(index, caret);
  if (typed.length > MAX_KEY_LENGTH || /^[0-9]/.test(typed)) return null;
  return { from: index - 2, typed };
}

/** Keys that fit what was typed: names that start with it first. */
export function suggestKeys(
  typed: string,
  keys: Iterable<string>,
  limit = 8,
): string[] {
  const needle = typed.toLowerCase();
  const starts: string[] = [];
  const contains: string[] = [];
  for (const key of [...keys].sort((a, b) => a.localeCompare(b))) {
    const lower = key.toLowerCase();
    if (lower.startsWith(needle)) starts.push(key);
    else if (needle !== "" && lower.includes(needle)) contains.push(key);
  }
  return [...starts, ...contains].slice(0, limit);
}

/**
 * Text with `${typed` before `caret` replaced by `${key}`, and the caret
 * just after it. In a finished reference the rest of the name goes too, and
 * its `}` or `:-fallback}` stays. Without a `}` or `:-` the letters after the
 * caret belong to the value, so they are kept.
 */
export function insertReference(
  text: string,
  caret: number,
  from: number,
  key: string,
): { text: string; caret: number } {
  const after = text.slice(caret);
  const restOfName = /^[A-Za-z0-9_]*(?=\}|:-)/.exec(after);
  const tail = restOfName ? after.slice(restOfName[0].length) : `}${after}`;
  const head = `${text.slice(0, from)}\${${key}`;
  return {
    text: head + tail,
    caret: head.length + (tail.startsWith("}") ? 1 : 0),
  };
}

/** Edit distance, for spotting a typo in a key name. */
function distance(a: string, b: string): number {
  let previous = Array.from({ length: b.length + 1 }, (_, index) => index);
  for (let i = 1; i <= a.length; i++) {
    const current = [i];
    for (let j = 1; j <= b.length; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      current[j] = Math.min(
        (previous[j] ?? 0) + 1,
        (current[j - 1] ?? 0) + 1,
        (previous[j - 1] ?? 0) + cost,
      );
    }
    previous = current;
  }
  return previous[b.length] ?? 0;
}

/**
 * The existing key a name that matched nothing most likely meant: a few
 * characters off, or one name the start of the other. Null when nothing is
 * close, so the hint shows without a suggestion.
 */
export function closestKey(
  name: string,
  keys: Iterable<string>,
): string | null {
  let best: { key: string; score: number } | null = null;
  for (const key of [...keys].sort((a, b) => a.localeCompare(b))) {
    if (key === name) continue;
    const score = distance(name, key);
    const prefix = key.startsWith(name) || name.startsWith(key);
    if (score > 2 && !prefix) continue;
    if (!best || score < best.score) best = { key, score };
  }
  return best?.key ?? null;
}

/**
 * `text` with every `${from}` written as `${to}`, and where the caret goes so
 * it stays on the same text. A caret inside a renamed reference goes after it.
 */
export function renameReference(
  text: string,
  from: string,
  to: string,
  caret: number,
): { text: string; caret: number } {
  const written = `\${${to}}`;
  let out = "";
  let at = 0;
  let moved = caret;
  for (const reference of scanReferences(text)) {
    if (reference.key !== from || reference.fallback !== null) continue;
    out += text.slice(at, reference.start) + written;
    at = reference.end;
    if (caret >= reference.end) moved = out.length + caret - reference.end;
    else if (caret > reference.start) moved = out.length;
  }
  return { text: out + text.slice(at), caret: moved };
}

/** `A`, `A and B`, `A, B and C`. */
function listKeys(keys: readonly string[]): string {
  if (keys.length < 2) return keys.join("");
  return `${keys.slice(0, -1).join(", ")} and ${keys[keys.length - 1]}`;
}

/** Why a reference was left as written, as a sentence for the reveal. */
export function unfilledReason(unfilled: UnfilledReference): string {
  const key = scanReferences(unfilled.reference)[0]?.key ?? unfilled.reference;
  switch (unfilled.reason) {
    case "missing":
      return `No secret is named ${key}.`;
    case "file":
      return `${key} is a file, and references can't name files.`;
    case "loop":
      return unfilled.keys.length === 1
        ? `${listKeys(unfilled.keys)} refers to itself, so this loop can't be filled in.`
        : `${listKeys(unfilled.keys)} refer to each other, so this loop can't be filled in.`;
    case "tooLarge":
      return `${key} would be over 64 KiB once filled in.`;
    case "valueTooLarge":
      return "This value would be over 64 KiB once filled in.";
    case "environmentTooLarge":
      return "This environment would be over 2 MiB once filled in.";
  }
}
