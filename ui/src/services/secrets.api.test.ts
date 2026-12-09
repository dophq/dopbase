import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { apiRequest, type ApiRequestOptions } from "./http.client";
import * as secrets from "./secrets.api";

vi.mock("./http.client", () => ({ apiRequest: vi.fn() }));

const request = vi.mocked(apiRequest);

beforeEach(() => {
  request.mockReset();
  request.mockResolvedValue({ message: "OK", data: {} });
});

function sent(): { path: string; method: string; body: unknown } {
  const [path, options] = request.mock.calls[0] ?? [];
  return {
    path: String(path),
    method: options?.method ?? "GET",
    body: options?.body,
  };
}

type Case = [string, () => Promise<unknown>, string, ApiRequestOptions];

const E = "/api/v1/environments/e1/secrets";

describe("secrets api", () => {
  const importRequest: secrets.ImportSecretsRequest = {
    mode: "replace",
    dryRun: true,
    entries: [{ key: "A", value: "1" }],
    keepFiles: true,
  };
  const importSignal = new AbortController().signal;
  const cases: Case[] = [
    ["listSecrets", () => secrets.listSecrets("e1"), E, { method: "GET" }],
    [
      "getSecret",
      () => secrets.getSecret("e1", "A B"),
      `${E}/A%20B`,
      { method: "GET" },
    ],
    [
      "deleteSecret",
      () => secrets.deleteSecret("e1", "A"),
      `${E}/A`,
      { method: "DELETE" },
    ],
    [
      "revealSecret",
      () => secrets.revealSecret("e1", "A"),
      `${E}/A/reveal`,
      { method: "POST" },
    ],
    [
      "revealSecret (resolve)",
      () => secrets.revealSecret("e1", "A", { resolve: true }),
      `${E}/A/reveal?references=resolve`,
      { method: "POST" },
    ],
    [
      "getEnvLayout",
      () => secrets.getEnvLayout("e1"),
      `${E}/layout`,
      { method: "GET" },
    ],
    [
      "importSecrets",
      () => secrets.importSecrets("e1", importRequest, importSignal),
      `${E}/import`,
      { method: "POST", body: importRequest, signal: importSignal },
    ],
    [
      "exportSecrets",
      () => secrets.exportSecrets("e1"),
      `${E}/export`,
      { method: "POST" },
    ],
    [
      "exportSecrets (options)",
      () =>
        secrets.exportSecrets("e1", {
          files: "exclude",
          references: "resolve",
        }),
      `${E}/export?files=exclude&references=resolve`,
      { method: "POST" },
    ],
    [
      "listSecretVersions",
      () => secrets.listSecretVersions("e1", "A"),
      `${E}/A/versions`,
      { method: "GET" },
    ],
    [
      "listSecretVersions (page)",
      () => secrets.listSecretVersions("e1", "A", { limit: 10, before: 5 }),
      `${E}/A/versions?limit=10&before=5`,
      { method: "GET" },
    ],
    [
      "revealSecretVersion",
      () => secrets.revealSecretVersion("e1", "A", 2),
      `${E}/A/versions/2/reveal`,
      { method: "POST" },
    ],
    [
      "rollbackSecret",
      () => secrets.rollbackSecret("e1", "A", 2, 3),
      `${E}/A/rollback`,
      { method: "POST", body: { version: 2, expectedVersion: 3 } },
    ],
    [
      "copySecrets",
      () => secrets.copySecrets("e1", "e2", ["A"], true),
      "/api/v1/environments/e1/copy-secrets",
      { method: "POST", body: { from: "e2", keys: ["A"], values: true } },
    ],
  ];

  it.each(cases)(
    "%s sends the right request",
    async (_name, call, path, options) => {
      await call();
      const [sentPath, sentOptions] = request.mock.calls[0] ?? [];
      expect(sentPath).toBe(path);
      expect({ ...sentOptions, method: sentOptions?.method ?? "GET" }).toEqual(
        options,
      );
    },
  );

  it("adds createOnly and file only when set", async () => {
    await secrets.setSecret("e1", "A", "v");
    expect(sent()).toMatchObject({
      path: `${E}/A`,
      method: "PUT",
      body: { value: "v" },
    });
    expect(sent().body).toEqual({ value: "v" });
    request.mockClear();
    const file = { name: "a.pem" } as unknown as NonNullable<
      Parameters<typeof secrets.setSecret>[3]
    >["file"];
    await secrets.setSecret("e1", "A", "v", { createOnly: true, file });
    expect(sent().body).toEqual({ value: "v", createOnly: true, file });
  });

  it("asks the server to generate a value and sends none", async () => {
    await secrets.generateSecret("e1", "A", { format: "hex", bytes: 16 });
    expect(sent()).toMatchObject({ path: `${E}/A`, method: "PUT" });
    expect(sent().body).toEqual({ generate: { format: "hex", bytes: 16 } });
  });

  // Safari before 17, Chrome before 113 and Firefox before 112 have no
  // URLSearchParams.size.
  describe("on a browser without URLSearchParams.size", () => {
    let size: { mockRestore(): void };

    beforeEach(() => {
      size = vi
        .spyOn(URLSearchParams.prototype, "size", "get")
        .mockReturnValue(undefined as unknown as number);
    });

    afterEach(() => {
      size.mockRestore();
    });

    it("still asks the export to leave file secrets out", async () => {
      await secrets.exportSecrets("e1", { files: "exclude" });
      expect(sent().path).toBe(`${E}/export?files=exclude`);
    });

    it("still asks for the versions before the given one", async () => {
      await secrets.listSecretVersions("e1", "A", { before: 5 });
      expect(sent().path).toBe(`${E}/A/versions?before=5`);
    });
  });
});
