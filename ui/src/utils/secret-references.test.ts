import { describe, expect, it } from "vitest";
import grammar from "./secret-reference-grammar.json";
import {
  closestKey,
  insertReference,
  openReferenceAt,
  referenceSegments,
  renameReference,
  scanReferences,
  splitSegmentsAt,
  suggestKeys,
  unknownReferences,
  unfilledReason,
} from "./secret-references";

/** The cases the server's resolver tests read too. */
const GRAMMAR = grammar as Array<{
  text: string;
  references: Array<{ key: string; fallback: string | null; raw: string }>;
}>;

describe("scanReferences", () => {
  it.each(GRAMMAR.map((entry) => [entry.text, entry.references] as const))(
    "reads %j the way the server does",
    (text, expected) => {
      const found = scanReferences(text).map(({ key, fallback, raw }) => ({
        key,
        fallback,
        raw,
      }));
      expect(found).toEqual(expected);
      for (const reference of scanReferences(text)) {
        expect(text.slice(reference.start, reference.end)).toBe(reference.raw);
      }
    },
  );
});

describe("referenceSegments", () => {
  const keys = new Set(["DB_USER", "DB_PASS"]);

  it("marks references to existing keys and keeps the rest as text", () => {
    expect(
      referenceSegments("pg://${DB_USER}:${DB_PASSWORD}@db", keys),
    ).toEqual([
      { text: "pg://", kind: "text" },
      { text: "${DB_USER}", kind: "reference" },
      { text: ":${DB_PASSWORD}@db", kind: "text" },
    ]);
  });

  it("marks a fallback reference even when its key is missing", () => {
    expect(referenceSegments("${PORT:-5432}", keys)).toEqual([
      { text: "${PORT:-5432}", kind: "reference" },
    ]);
  });

  it("joins back to the text", () => {
    const text = "a ${DB_USER} b ${X} c ${DB_PASS:-x}";
    expect(
      referenceSegments(text, keys)
        .map((segment) => segment.text)
        .join(""),
    ).toBe(text);
  });
});

describe("unknownReferences", () => {
  it("lists names that match no key, once each, and skips fallbacks", () => {
    expect(
      unknownReferences(
        "${DB_USER} ${DB_PASSWORD} ${HOME} ${DB_PASSWORD} ${PORT:-1}",
        new Set(["DB_USER"]),
      ),
    ).toEqual(["DB_PASSWORD", "HOME"]);
  });
});

describe("openReferenceAt", () => {
  it("finds the unfinished reference before the caret", () => {
    expect(openReferenceAt("pgsql://${DB_", 13)).toEqual({
      from: 8,
      typed: "DB_",
    });
    expect(openReferenceAt("${", 2)).toEqual({ from: 0, typed: "" });
  });

  it("ignores text that isn't an open reference", () => {
    expect(openReferenceAt("$DB_", 4)).toBeNull();
    expect(openReferenceAt("${ DB", 5)).toBeNull();
    expect(openReferenceAt("${1A", 4)).toBeNull();
    expect(openReferenceAt("${DB_USER}", 10)).toBeNull();
  });

  it("works with the caret in the middle of a word", () => {
    expect(openReferenceAt("${DB_USER}", 4)).toEqual({ from: 0, typed: "DB" });
  });
});

describe("suggestKeys", () => {
  const keys = ["SENTRY_DSN", "DB_USER", "DB_PASS", "API_DB_HOST"];

  it("puts names that start with what was typed first", () => {
    expect(suggestKeys("DB", keys)).toEqual([
      "DB_PASS",
      "DB_USER",
      "API_DB_HOST",
    ]);
  });

  it("lists every key, sorted, for an empty start", () => {
    expect(suggestKeys("", keys)).toEqual([
      "API_DB_HOST",
      "DB_PASS",
      "DB_USER",
      "SENTRY_DSN",
    ]);
  });

  it("matches without regard to case but keeps the key as stored", () => {
    expect(suggestKeys("sen", keys)).toEqual(["SENTRY_DSN"]);
  });
});

describe("insertReference", () => {
  it("completes the reference and moves the caret after it", () => {
    expect(insertReference("pgsql://${DB_ tail", 13, 8, "DB_PASS")).toEqual({
      text: "pgsql://${DB_PASS} tail",
      caret: 18,
    });
  });

  it("doesn't double a closing brace that is already there", () => {
    expect(insertReference("${DB_}", 5, 0, "DB_USER")).toEqual({
      text: "${DB_USER}",
      caret: 10,
    });
  });

  it("replaces the whole name when the caret is inside a finished reference", () => {
    expect(insertReference("a ${user} b", 5, 2, "user_id")).toEqual({
      text: "a ${user_id} b",
      caret: 12,
    });
  });

  it("keeps the fallback of the reference it renames", () => {
    expect(insertReference("${port:-5432}", 4, 0, "DB_PORT")).toEqual({
      text: "${DB_PORT:-5432}",
      caret: 9,
    });
  });

  it("leaves text after an unfinished reference alone", () => {
    expect(insertReference("${DB_host", 5, 0, "DB_USER")).toEqual({
      text: "${DB_USER}host",
      caret: 10,
    });
  });
});

describe("closestKey", () => {
  const keys = ["DB_PASS", "DB_USER", "SENTRY_DSN"];

  it("offers a key a few characters off", () => {
    expect(closestKey("DB_PASSWORD", keys)).toBe("DB_PASS");
    expect(closestKey("DB_USR", keys)).toBe("DB_USER");
  });

  it("offers nothing when no key is close", () => {
    expect(closestKey("HOME", keys)).toBeNull();
  });
});

describe("renameReference", () => {
  it("rewrites the plain references to one name and nothing else", () => {
    expect(
      renameReference(
        "${DB_PASSWORD} ${DB_PASSWORD:-x} ${OTHER}",
        "DB_PASSWORD",
        "DB_PASS",
        0,
      ).text,
    ).toBe("${DB_PASS} ${DB_PASSWORD:-x} ${OTHER}");
  });

  // `|` is the caret.
  it.each([
    ["before every reference", "a|=${OLD}", "a|=${LONGER}"],
    ["right in front of one", "a=|${OLD}", "a=|${LONGER}"],
    ["inside one", "a=${O|LD}b", "a=${LONGER}|b"],
    ["right after one", "a=${OLD}|b", "a=${LONGER}|b"],
    ["between two", "${OLD}x|y${OLD}", "${LONGER}x|y${LONGER}"],
    ["after two", "${OLD}${OLD}x|y", "${LONGER}${LONGER}x|y"],
  ])("keeps a caret %s on its text", (_, before, after) => {
    const renamed = renameReference(
      before.replace("|", ""),
      "OLD",
      "LONGER",
      before.indexOf("|"),
    );
    expect(
      `${renamed.text.slice(0, renamed.caret)}|${renamed.text.slice(renamed.caret)}`,
    ).toBe(after);
  });
});

describe("splitSegmentsAt", () => {
  it("cuts the segments at an index and keeps each one's kind", () => {
    const segments = referenceSegments(
      "pg://${DB_USER}@db",
      new Set(["DB_USER"]),
    );
    expect(splitSegmentsAt(segments, 9)).toEqual({
      before: [
        { text: "pg://", kind: "text" },
        { text: "${DB", kind: "reference" },
      ],
      after: [
        { text: "_USER}", kind: "reference" },
        { text: "@db", kind: "text" },
      ],
    });
    expect(splitSegmentsAt(segments, 0).before).toEqual([]);
    expect(splitSegmentsAt(segments, 18).after).toEqual([]);
  });
});

describe("closestKey with the name itself listed", () => {
  it("skips an exact match and suggests the near one", () => {
    expect(closestKey("API_KEY", ["API_KEY", "API_KEYS"])).toBe("API_KEYS");
  });
});

describe("unfilledReason", () => {
  it("names the key that no secret has", () => {
    expect(unfilledReason({ reference: "${DB_PASS}", reason: "missing" })).toBe(
      "No secret is named DB_PASS.",
    );
  });

  it("says two secrets in a loop refer to each other", () => {
    expect(
      unfilledReason({
        reference: "${DB_DSN}",
        reason: "loop",
        keys: ["DB_DSN", "DB_HOST"],
      }),
    ).toBe(
      "DB_DSN and DB_HOST refer to each other, so this loop can't be filled in.",
    );
  });

  it("lists three or more secrets in a loop with commas", () => {
    expect(
      unfilledReason({
        reference: "${A}",
        reason: "loop",
        keys: ["A", "B", "C"],
      }),
    ).toBe("A, B and C refer to each other, so this loop can't be filled in.");
  });

  it("says a secret that names itself refers to itself", () => {
    expect(
      unfilledReason({ reference: "${SELF}", reason: "loop", keys: ["SELF"] }),
    ).toBe("SELF refers to itself, so this loop can't be filled in.");
  });

  it("names the key of a reference written with a fallback", () => {
    expect(
      unfilledReason({ reference: "${BIG:-small}", reason: "tooLarge" }),
    ).toBe("BIG would be over 64 KiB once filled in.");
  });
});
