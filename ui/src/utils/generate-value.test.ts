import { afterEach, describe, expect, it, vi } from "vitest";
import { parseEnvFile } from "./env-file";
import {
  generatePassword,
  generateValue,
  opensslCommand,
  PASSWORD_SYMBOLS,
} from "./generate-value";
import { SECRET_KINDS, secretKind } from "./secret-kinds";

afterEach(() => vi.restoreAllMocks());

/** Makes the first draw of random bytes these, and the later ones real. */
function firstDraw(bytes: (index: number) => number): void {
  vi.spyOn(crypto, "getRandomValues").mockImplementationOnce((target) => {
    const view = target as unknown as Uint8Array;
    view.forEach((_, index) => (view[index] = bytes(index)));
    return target;
  });
}

describe("generateValue", () => {
  const alphabets: Record<string, RegExp> = {
    token: /^[0-9A-Za-z]{43}$/,
    "url-safe-token": /^[0-9A-Za-z_-]{43}$/,
    hex: /^[0-9a-f]{64}$/,
    "aes-256": /^[0-9A-Za-z+/]{43}=$/,
    "aes-128": /^[0-9A-Za-z+/]{22}==$/,
  };

  it.each(SECRET_KINDS.map((kind) => [kind.id, kind.generate] as const))(
    "makes a %s in its own alphabet and length",
    (id, spec) => {
      expect(generateValue(spec)).toMatch(alphabets[id]!);
    },
  );

  it("writes the random bytes in the format asked for", () => {
    const written = (id: string) => {
      firstDraw((index) => (index === 0 ? 0 : 255));
      return generateValue(secretKind(id).generate);
    };

    expect(written("hex")).toBe(`00${"ff".repeat(31)}`);
    expect(written("aes-128")).toBe("AP///////////////////w==");
    expect(written("url-safe-token")).toBe(`AP${"_".repeat(40)}8`);
  });

  it("skips bytes that would favour the first characters", () => {
    // 249 is past 4 × 62; kept, it would be a "1".
    firstDraw((index) => (index === 0 ? 249 : 0));

    expect(generateValue(secretKind("token").generate)).toBe("0".repeat(43));
  });
});

describe("generatePassword", () => {
  it.each([16, 32, 128])("is %i characters long when asked", (length) => {
    expect(generatePassword(length, true)).toHaveLength(length);
  });

  it("redraws a password that misses a character type", () => {
    firstDraw(() => 0);

    const password = generatePassword(16, true);

    expect(password).toMatch(/[0-9]/);
    expect(password).toMatch(/[A-Z]/);
    expect(password).toMatch(/[a-z]/);
    expect(password).toMatch(/[-_.~!*]/);
  });

  it("refuses a length that can't hold every character type", () => {
    expect(() => generatePassword(3, true)).toThrow(RangeError);
  });

  it("has only letters and digits without symbols", () => {
    expect(generatePassword(128, false)).toMatch(/^[0-9A-Za-z]{128}$/);
  });

  it("uses symbols that need no quotes in .env and no escaping in a URL", () => {
    const { entries } = parseEnvFile(`PASSWORD=${PASSWORD_SYMBOLS}`);
    const url = new URL(`postgres://app:${PASSWORD_SYMBOLS}@db/app`);

    expect(entries).toMatchObject([
      { key: "PASSWORD", value: PASSWORD_SYMBOLS },
    ]);
    expect(url.password).toBe(PASSWORD_SYMBOLS);
  });
});

describe("opensslCommand", () => {
  it.each([
    ["hex", "openssl rand -hex 32"],
    ["aes-256", "openssl rand -base64 32"],
    ["aes-128", "openssl rand -base64 16"],
    ["token", null],
    ["url-safe-token", null],
  ])("for %s is %s", (id, command) => {
    expect(opensslCommand(secretKind(id).generate)).toBe(command);
  });
});
