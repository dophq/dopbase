import { describe, expect, it } from "vitest";
import type { GenerateSpec } from "~/services/secrets.api";
import { SECRET_KINDS, secretKind } from "./secret-kinds";

/** How many characters the server makes for a spec. */
function length({ format, bytes }: GenerateSpec): number {
  switch (format) {
    case "base62":
      return Math.ceil((bytes * 8) / Math.log2(62));
    case "hex":
      return bytes * 2;
    case "base64":
      return Math.ceil(bytes / 3) * 4;
    case "base64url":
      return Math.ceil((bytes * 4) / 3);
  }
}

describe("secret kinds", () => {
  it.each(SECRET_KINDS.map((kind) => [kind.id, kind] as const))(
    "%s names the length its spec makes",
    (_id, kind) => {
      expect(kind.label).toContain(`${length(kind.generate)} characters`);
    },
  );

  it("falls back to Token for an id that isn't a kind", () => {
    expect(secretKind("aes-128").generate).toEqual({
      format: "base64",
      bytes: 16,
    });
    expect(secretKind("gone").generate).toEqual({
      format: "base62",
      bytes: 32,
    });
  });
});
