import { grant } from "../harness/helpers.ts";
import { about, expect, step, test, useServer } from "../harness/index.ts";
import { QUIET, expectError, expectOk } from "./support.ts";

// History keeps 3 versions here, so the retention test can push past it.
// Members (for the 403 cases) need RBAC.
const HISTORY = 3;
const app = useServer({
  env: {
    DOPBASE_RBAC: "true",
    DOPBASE_SECRET_HISTORY_VERSIONS: String(HISTORY),
  },
});

const secretPath = (envId: string, key: string) =>
  `/environments/${envId}/secrets/${key}`;

test(
  "secret create, read, update and delete",
  {
    tag: "@secrets",
    annotation: about(
      "PUT creates version 1 and then version 2, listing and reading show metadata but never values, createOnly refuses to overwrite, bad keys are 422, and DELETE removes the secret.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const [first, second] = [app.value(), app.value()];
    await step(
      "PUT /environments/{id}/secrets/API_KEY creates version 1",
      async () => {
        expect(
          expectOk(
            await app.api.put(secretPath(env.id, "API_KEY"), { value: first }),
          ),
        ).toMatchObject({ key: "API_KEY", version: 1 });
      },
    );
    await step(
      "PUT the same key with a new value saves version 2",
      async () => {
        expect(
          expectOk(
            await app.api.put(secretPath(env.id, "API_KEY"), { value: second }),
          ).version,
        ).toBe(2);
      },
    );
    await step("PUT with createOnly on an existing key is 409", async () => {
      expectError(
        await app.api.put(secretPath(env.id, "API_KEY"), {
          value: app.value(),
          createOnly: true,
        }),
        409,
        "SECRET_VERSION_CONFLICT",
      );
    });
    await step("PUT with an invalid key is 422", async () => {
      expectError(
        await app.api.put(secretPath(env.id, "bad-key"), {
          value: app.value(),
        }),
        422,
        "SECRET_KEY_INVALID",
      );
    });
    await step(
      "GET /environments/{id}/secrets lists keys without values",
      async () => {
        const list = expectOk(
          await app.api.get(`/environments/${env.id}/secrets`),
        );
        expect(list).toEqual([
          expect.objectContaining({ key: "API_KEY", version: 2 }),
        ]);
        expect(JSON.stringify(list)).not.toContain(second);
      },
    );
    await step(
      "GET /environments/{id}/secrets/API_KEY shows metadata only",
      async () => {
        const item = expectOk(await app.api.get(secretPath(env.id, "API_KEY")));
        expect(item).toMatchObject({ key: "API_KEY", version: 2 });
        expect(item.value).toBeUndefined();
      },
    );
    await step("DELETE /environments/{id}/secrets/API_KEY", async () => {
      expectOk(await app.api.delete(secretPath(env.id, "API_KEY")));
    });
    await step(
      "The deleted secret is 404 to read, reveal and delete",
      async () => {
        expectError(
          await app.api.get(secretPath(env.id, "API_KEY")),
          404,
          "SECRET_NOT_FOUND",
        );
        expectError(
          await app.api.post(`${secretPath(env.id, "API_KEY")}/reveal`),
          404,
          "SECRET_NOT_FOUND",
        );
        expectError(
          await app.api.delete(secretPath(env.id, "API_KEY")),
          404,
          "SECRET_NOT_FOUND",
        );
        expect(
          expectOk(await app.api.get(`/environments/${env.id}/secrets`)),
        ).toEqual([]);
      },
    );
    await step("Secret routes on an unknown environment are 404", async () => {
      expectError(
        await app.api.get("/environments/env_000000/secrets"),
        404,
        "ENVIRONMENT_NOT_FOUND",
      );
    });
  },
);

test(
  "secret access needs the right level",
  {
    tag: "@secrets",
    annotation: about(
      "Without a session secret routes are 401; a Member with metadata sees keys but can't reveal (403), and at read can reveal but not write (403).",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const value = await app.make.secret(env, "API_KEY");
    const member = await app.make.user();
    const api = await app.apiAs(member);
    await step("Without a session list, reveal and PUT are 401", async () => {
      const anonymous = await app.anonymousApi();
      expectError(await anonymous.get(`/environments/${env.id}/secrets`), 401);
      expectError(
        await anonymous.post(`${secretPath(env.id, "API_KEY")}/reveal`),
        401,
      );
      expectError(
        await anonymous.put(secretPath(env.id, "API_KEY"), {
          value: app.value(),
        }),
        401,
      );
    });
    await step(
      "A Member with no grant gets 404 for the environment",
      async () => {
        expectError(
          await api.get(`/environments/${env.id}/secrets`),
          404,
          "ENVIRONMENT_NOT_FOUND",
        );
      },
    );
    await grant(app, member, "metadata", { environment: env.id });
    await step(
      "At metadata the Member lists keys but reveal is 403",
      async () => {
        expect(
          expectOk(await api.get(`/environments/${env.id}/secrets`)),
        ).toHaveLength(1);
        expectError(
          await api.post(`${secretPath(env.id, "API_KEY")}/reveal`),
          403,
          "AUTHORIZATION_DENIED",
        );
      },
    );
    await grant(app, member, "read", { environment: env.id });
    await step(
      "At read the Member reveals but PUT and DELETE are 403",
      async () => {
        expect(
          expectOk(await api.post(`${secretPath(env.id, "API_KEY")}/reveal`))
            .value,
        ).toBe(value);
        expectError(
          await api.put(secretPath(env.id, "API_KEY"), { value: app.value() }),
          403,
          "AUTHORIZATION_DENIED",
        );
        expectError(
          await api.delete(secretPath(env.id, "API_KEY")),
          403,
          "AUTHORIZATION_DENIED",
        );
      },
    );
  },
);

test(
  "reveal, versions, version reveal and rollback",
  {
    tag: "@secrets",
    annotation: about(
      "Each write is a version; old versions can be revealed, and rolling back to version 1 saves its value as version 3 without touching history.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const v1 = await app.make.secret(env, "API_KEY");
    const v2 = await app.make.secret(env, "API_KEY");
    const path = secretPath(env.id, "API_KEY");
    await step(
      "POST /environments/{id}/secrets/API_KEY/reveal shows version 2",
      async () => {
        expect(expectOk(await app.api.post(`${path}/reveal`))).toEqual({
          key: "API_KEY",
          value: v2,
          version: 2,
        });
      },
    );
    await step(
      "GET …/API_KEY/versions lists 2 versions, newest first",
      async () => {
        const page = expectOk(await app.api.get(`${path}/versions`));
        expect(page.items.map((v: { version: number }) => v.version)).toEqual([
          2, 1,
        ]);
        expect(page.items[0]).toMatchObject({
          current: true,
          changeType: "updated",
        });
        expect(page.items[1]).toMatchObject({
          current: false,
          changeType: "created",
        });
        expect(page.retainedVersions).toBe(HISTORY);
      },
    );
    await step("GET …/versions?limit=1 pages with nextBefore", async () => {
      const page = expectOk(await app.api.get(`${path}/versions?limit=1`));
      expect(page.items).toHaveLength(1);
      expect(page.nextBefore).toBe(2);
      const next = expectOk(
        await app.api.get(`${path}/versions?limit=1&before=${page.nextBefore}`),
      );
      expect(next.items.map((v: { version: number }) => v.version)).toEqual([
        1,
      ]);
    });
    await step(
      "POST …/API_KEY/versions/1/reveal shows the first value",
      async () => {
        expect(
          expectOk(await app.api.post(`${path}/versions/1/reveal`)).value,
        ).toBe(v1);
      },
    );
    await step("POST …/versions/9/reveal is 404", async () => {
      expectError(
        await app.api.post(`${path}/versions/9/reveal`),
        404,
        "SECRET_VERSION_NOT_FOUND",
      );
    });
    await step(
      "POST …/rollback with a stale expectedVersion is 409",
      async () => {
        expectError(
          await app.api.post(`${path}/rollback`, {
            version: 1,
            expectedVersion: 1,
          }),
          409,
          "SECRET_VERSION_CONFLICT",
        );
      },
    );
    await step("POST …/API_KEY/rollback to version 1", async () => {
      expect(
        expectOk(
          await app.api.post(`${path}/rollback`, {
            version: 1,
            expectedVersion: 2,
          }),
        ),
      ).toMatchObject({
        key: "API_KEY",
        version: 3,
        sourceVersion: 1,
        previousVersion: 2,
      });
    });
    await step("The current value is version 1's, as version 3", async () => {
      expect(expectOk(await app.api.post(`${path}/reveal`))).toMatchObject({
        value: v1,
        version: 3,
      });
    });
    await step(
      "Versions list shows 3 entries, the newest a rollback",
      async () => {
        const page = expectOk(await app.api.get(`${path}/versions`));
        expect(page.items).toHaveLength(3);
        expect(page.items[0]).toMatchObject({
          version: 3,
          sourceVersion: 1,
          current: true,
        });
      },
    );
    await step("Rolling back to the current version is 409", async () => {
      expectError(
        await app.api.post(`${path}/rollback`, { version: 3 }),
        409,
        "SECRET_VERSION_IS_CURRENT",
      );
    });
    await step(
      "Rolling back to a version that never existed is 404",
      async () => {
        expectError(
          await app.api.post(`${path}/rollback`, { version: 42 }),
          404,
          "SECRET_VERSION_NOT_FOUND",
        );
      },
    );
  },
);

test(
  "copy one secret, copy many, and compare two environments",
  {
    tag: "@secrets",
    annotation: about(
      "Copying moves a value from one environment to another, copy-secrets copies a set of keys (or only their names), and compare shows which keys differ.",
    ),
  },
  async () => {
    const project = await app.make.project();
    const dev = await app.make.environment({ project, name: "dev" });
    const prod = await app.make.environment({ project, name: "prod" });
    const apiKey = await app.make.secret(dev, "API_KEY");
    const dbUrl = await app.make.secret(dev, "DB_URL");
    await app.make.secret(dev, "ONLY_DEV");
    await app.make.secret(prod, "DB_URL");
    await step(
      "POST /environments/{prod}/secrets/API_KEY/copy from dev",
      async () => {
        expect(
          expectOk(
            await app.api.post(`${secretPath(prod.id, "API_KEY")}/copy`, {
              from: dev.id,
            }),
          ),
        ).toMatchObject({ key: "API_KEY", version: 1 });
        const revealed = await app.api.must(
          "POST",
          `${secretPath(prod.id, "API_KEY")}/reveal`,
          {},
          { record: false },
        );
        expect(revealed.value).toBe(apiKey);
      },
    );
    await step("Copying a key the source doesn't have is 404", async () => {
      expectError(
        await app.api.post(`${secretPath(prod.id, "MISSING")}/copy`, {
          from: dev.id,
        }),
        404,
        "SECRET_NOT_FOUND",
      );
    });
    await step("GET /environments/{dev}/compare?with={prod}", async () => {
      const compare = expectOk(
        await app.api.get(`/environments/${dev.id}/compare?with=${prod.id}`),
      );
      expect(compare.base.id).toBe(dev.id);
      expect(compare.environments.map((e: { id: string }) => e.id)).toEqual([
        prod.id,
      ]);
      const byKey = Object.fromEntries(
        compare.keys.map((k: { key: string; others: unknown[] }) => [
          k.key,
          k.others[0],
        ]),
      );
      expect(byKey.API_KEY).toMatchObject({ sameAsBase: true });
      expect(byKey.DB_URL).toMatchObject({ sameAsBase: false });
      expect(byKey.ONLY_DEV).toMatchObject({ version: null });
    });
    await step("Compare with an unknown environment is 404", async () => {
      expect(
        (await app.api.get(`/environments/${dev.id}/compare?with=env_000000`))
          .status,
      ).toBe(404);
    });
    await step(
      "POST /environments/{prod}/copy-secrets DB_URL and ONLY_DEV",
      async () => {
        const copied = expectOk(
          await app.api.post(`/environments/${prod.id}/copy-secrets`, {
            from: dev.id,
            keys: ["DB_URL", "ONLY_DEV"],
            values: true,
          }),
        );
        // Keys the target already has are skipped, never overwritten.
        expect(copied.copiedKeys).toEqual(["ONLY_DEV"]);
        expect(copied.skippedKeys).toEqual(["DB_URL"]);
        const revealed = await app.api.must(
          "POST",
          `${secretPath(prod.id, "DB_URL")}/reveal`,
          {},
          { record: false },
        );
        expect(revealed.value).not.toBe(dbUrl);
      },
    );
    await step("POST …/copy-secrets with no keys is 422", async () => {
      expectError(
        await app.api.post(`/environments/${prod.id}/copy-secrets`, {
          from: dev.id,
          keys: [],
        }),
        422,
        "COPY_KEYS_REQUIRED",
      );
    });
    await step("After copying, only DB_URL still differs", async () => {
      const compare = expectOk(
        await app.api.get(`/environments/${dev.id}/compare?with=${prod.id}`),
      );
      const differs = compare.keys
        .filter(
          (k: { others: { sameAsBase: boolean }[] }) => !k.others[0].sameAsBase,
        )
        .map((k: { key: string }) => k.key);
      expect(differs).toEqual(["DB_URL"]);
    });
  },
);

test(
  "import and export: merge, replace and the .env layout",
  {
    tag: "@secrets",
    annotation: about(
      "A merge import previews then applies; a replace needs a preview revision and deletes what's missing; a stale revision is 409; export returns the values and the stored .env layout.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const kept = await app.make.secret(env, "KEPT");
    const old = await app.make.secret(env, "DROPPED");
    const [a, b] = [app.value(), app.value()];
    const layout = "# app settings\nKEPT=\nNEW_A=\n\n# later\nNEW_B=\n";
    const importPath = `/environments/${env.id}/secrets/import`;
    const preview = await step(
      "POST …/secrets/import as a merge dry run",
      async () => {
        const result = expectOk(
          await app.api.post(importPath, {
            mode: "merge",
            dryRun: true,
            entries: [
              { key: "KEPT", value: kept },
              { key: "NEW_A", value: a },
            ],
          }),
        );
        expect(result).toMatchObject({
          dryRun: true,
          addedKeys: ["NEW_A"],
          unchangedKeys: ["KEPT"],
          updatedKeys: [],
          deletedKeys: [],
        });
        return result;
      },
    );
    await step("The dry run changed nothing", async () => {
      const keys = (
        await app.api.must(
          "GET",
          `/environments/${env.id}/secrets`,
          undefined,
          {
            record: false,
          },
        )
      ).map((s: { key: string }) => s.key);
      expect(keys.sort()).toEqual(["DROPPED", "KEPT"]);
    });
    await step(
      "POST …/secrets/import merge applies it with the layout",
      async () => {
        const result = expectOk(
          await app.api.post(importPath, {
            mode: "merge",
            entries: [
              { key: "KEPT", value: kept },
              { key: "NEW_A", value: a },
            ],
            envLayout: layout,
            expectedRevision: preview.revision,
          }),
        );
        expect(result).toMatchObject({ dryRun: false, addedKeys: ["NEW_A"] });
      },
    );
    await step("GET …/secrets/layout returns the stored layout", async () => {
      expect(
        expectOk(await app.api.get(`/environments/${env.id}/secrets/layout`))
          .layout,
      ).toBe(layout);
    });
    await step("A replace import without a preview is 409", async () => {
      expectError(
        await app.api.post(importPath, {
          mode: "replace",
          entries: [{ key: "NEW_B", value: b }],
        }),
        409,
        "IMPORT_PREVIEW_REQUIRED",
      );
    });
    await step("A replace with a stale revision is 409", async () => {
      expectError(
        await app.api.post(importPath, {
          mode: "replace",
          entries: [{ key: "NEW_B", value: b }],
          expectedRevision: preview.revision,
        }),
        409,
        "IMPORT_PREVIEW_STALE",
      );
    });
    await step(
      "A replace previews, then applies with the revision",
      async () => {
        const entries = [
          { key: "KEPT", value: kept },
          { key: "NEW_A", value: a },
          { key: "NEW_B", value: b },
        ];
        const dry = expectOk(
          await app.api.post(importPath, {
            mode: "replace",
            dryRun: true,
            entries,
          }),
        );
        expect(dry.deletedKeys).toEqual(["DROPPED"]);
        expect(dry.addedKeys).toEqual(["NEW_B"]);
        const applied = expectOk(
          await app.api.post(importPath, {
            mode: "replace",
            entries,
            expectedRevision: dry.revision,
          }),
        );
        expect(applied.deletedKeys).toEqual(["DROPPED"]);
      },
    );
    await step("An import with a duplicate key is 422", async () => {
      expectError(
        await app.api.post(importPath, {
          mode: "merge",
          entries: [
            { key: "DUP", value: a },
            { key: "DUP", value: b },
          ],
        }),
        422,
        "IMPORT_DUPLICATE_KEY",
      );
    });
    await step(
      "POST …/secrets/export returns every value and the layout",
      async () => {
        const exported = expectOk(
          await app.api.post(`/environments/${env.id}/secrets/export`),
        );
        const values = Object.fromEntries(
          exported.entries.map((e: { key: string; value: string }) => [
            e.key,
            e.value,
          ]),
        );
        expect(values).toEqual({ KEPT: kept, NEW_A: a, NEW_B: b });
        expect(values).not.toHaveProperty("DROPPED");
        expect(exported.envLayout).toBe(layout);
        expect(exported.revision).toMatch(/^[0-9a-f]{64}$/);
        expect(JSON.stringify(exported)).not.toContain(old);
      },
    );
    await step("Export without a session is 401", async () => {
      expectError(
        await (
          await app.anonymousApi()
        ).post(`/environments/${env.id}/secrets/export`),
        401,
      );
    });
  },
);

test(
  "PUT with generate stores a random value it never sends back",
  {
    tag: "@secrets",
    annotation: about(
      "PUT with generate stores a value of the asked format and size, the response holds only metadata, and a request with both value and generate is 422 SECRET_GENERATE_INVALID.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const path = secretPath(env.id, "SESSION_SECRET");
    let saved: unknown;
    await step("PUT SESSION_SECRET with generate hex:32", async () => {
      saved = expectOk(
        await app.api.put(path, { generate: { format: "hex", bytes: 32 } }),
      );
      expect(saved).toMatchObject({ key: "SESSION_SECRET", version: 1 });
    });
    await step(
      "Reveal gives 64 hex characters the PUT never returned",
      async () => {
        const { value } = expectOk<{ value: string }>(
          await app.api.post(`${path}/reveal`),
        );
        expect(value).toMatch(/^[0-9a-f]{64}$/);
        expect(JSON.stringify(saved)).not.toContain(value);
      },
    );
    await step("PUT with both value and generate is 422", async () => {
      expectError(
        await app.api.put(secretPath(env.id, "BOTH"), {
          value: app.value(),
          generate: { format: "hex" },
        }),
        422,
        "SECRET_GENERATE_INVALID",
      );
    });
  },
);

test(
  "history keeps DOPBASE_SECRET_HISTORY_VERSIONS versions",
  {
    tag: "@secrets",
    annotation: about(
      "With DOPBASE_SECRET_HISTORY_VERSIONS=3, five writes keep the values of the last three versions; older ones stay in history but are gone (410) for reveal and rollback.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const values: string[] = [];
    for (let i = 0; i < 5; i++)
      values.push(await app.make.secret(env, "ROTATED"));
    const path = secretPath(env.id, "ROTATED");
    await step(
      "GET …/ROTATED/versions: only 5, 4 and 3 are restorable",
      async () => {
        const page = expectOk(await app.api.get(`${path}/versions`));
        // Pruned versions keep their history row, without a value.
        expect(
          page.items.map((v: { version: number; restorable: boolean }) => [
            v.version,
            v.restorable,
          ]),
        ).toEqual([
          [5, true],
          [4, true],
          [3, true],
          [2, false],
          [1, false],
        ]);
        expect(page.retainedVersions).toBe(HISTORY);
      },
    );
    await step("Version 3 still reveals", async () => {
      expect(
        expectOk(await app.api.post(`${path}/versions/3/reveal`)).value,
      ).toBe(values[2]);
    });
    await step("Version 1 is pruned: reveal is 410", async () => {
      expectError(
        await app.api.post(`${path}/versions/1/reveal`),
        410,
        "SECRET_VERSION_EXPIRED",
      );
    });
    await step("Rolling back to pruned version 2 is 410", async () => {
      expectError(
        await app.api.post(`${path}/rollback`, { version: 2 }),
        410,
        "SECRET_VERSION_EXPIRED",
      );
    });
  },
);

test(
  "a file secret keeps its name, encoding and size",
  {
    tag: "@secrets",
    annotation: about(
      "A value stored with a file tag comes back with the file's name, encoding and size from every read. A text file is kept byte for byte and a binary file as base64. A typed value drops the tag, a rollback and a copy bring it along, and a bad tag is 422.",
    ),
  },
  async () => {
    const project = await app.make.project();
    const env = await app.make.environment({ project });
    const pem = `-----BEGIN CERTIFICATE-----\r\n${app.value()}\r\n-----END CERTIFICATE-----\n`;
    const keystore = Buffer.from([0xfe, 0xed, 0xfe, 0xed, 0x00, 0x02]);
    const tag = { name: "release.jks", encoding: "base64", size: 6 };

    await step("PUT TLS_CERT with a text file tag", async () => {
      const saved = expectOk(
        await app.api.put(secretPath(env.id, "TLS_CERT"), {
          value: pem,
          // Only the file's own name is kept.
          file: { name: "certs/server.pem", encoding: "text" },
        }),
      );
      expect(saved.file).toEqual({
        name: "server.pem",
        encoding: "text",
        size: Buffer.byteLength(pem),
      });
    });
    await step("PUT KEYSTORE with a base64 file tag", async () => {
      const saved = expectOk(
        await app.api.put(secretPath(env.id, "KEYSTORE"), {
          value: keystore.toString("base64"),
          file: { name: "release.jks", encoding: "base64" },
        }),
      );
      // The size is the file's, not the base64 text's.
      expect(saved.file).toEqual(tag);
    });
    await step("PUT with base64 that doesn't decode is 422", async () => {
      expectError(
        await app.api.put(secretPath(env.id, "BROKEN"), {
          value: "not base64!",
          file: { name: "release.jks", encoding: "base64" },
        }),
        422,
        "SECRET_FILE_INVALID",
      );
    });
    await step("PUT an empty file is 422", async () => {
      expectError(
        await app.api.put(secretPath(env.id, "EMPTY"), {
          value: "",
          file: { name: "empty.pem", encoding: "text" },
        }),
        422,
        "SECRET_FILE_INVALID",
      );
    });
    await step("GET the list shows the file on both, no values", async () => {
      const list = expectOk<any[]>(
        await app.api.get(`/environments/${env.id}/secrets`),
      );
      expect(list.map((s) => s.key)).toEqual(["KEYSTORE", "TLS_CERT"]);
      expect(list[0].file).toEqual(tag);
      expect(list[1].file.name).toBe("server.pem");
      expect(JSON.stringify(list)).not.toContain("BEGIN CERTIFICATE");
    });
    await step("GET one secret shows its file", async () => {
      expect(
        expectOk(await app.api.get(secretPath(env.id, "KEYSTORE"))).file,
      ).toEqual(tag);
    });
    await step("POST reveal returns the value and the file", async () => {
      const text = expectOk(
        await app.api.post(`${secretPath(env.id, "TLS_CERT")}/reveal`),
      );
      expect(text.value).toBe(pem);
      expect(text.file.encoding).toBe("text");
      const binary = expectOk(
        await app.api.post(`${secretPath(env.id, "KEYSTORE")}/reveal`),
      );
      expect(binary.file).toEqual(tag);
      expect(Buffer.from(binary.value, "base64").toString("hex")).toBe(
        keystore.toString("hex"),
      );
    });
    await step(
      "GET the runtime route says which entries are files",
      async () => {
        const runtime = expectOk(
          await app.api.get(`/environments/${env.id}/secrets/runtime`),
        );
        expect(runtime.files.KEYSTORE).toEqual(tag);
        expect(runtime.files.TLS_CERT.name).toBe("server.pem");
      },
    );

    await step("PUT KEYSTORE with a typed value drops the tag", async () => {
      const saved = expectOk(
        await app.api.put(secretPath(env.id, "KEYSTORE"), {
          value: app.value(),
        }),
      );
      expect(saved.version).toBe(2);
      expect(saved).not.toHaveProperty("file");
    });
    await step("GET versions shows v1 as the file", async () => {
      const page = expectOk(
        await app.api.get(`${secretPath(env.id, "KEYSTORE")}/versions`),
      );
      expect(page.items[0]).not.toHaveProperty("file");
      expect(page.items[1].file).toEqual(tag);
    });
    await step("POST the version reveal returns v1's file", async () => {
      const old = expectOk(
        await app.api.post(
          `${secretPath(env.id, "KEYSTORE")}/versions/1/reveal`,
        ),
      );
      expect(old.file).toEqual(tag);
      expect(Buffer.from(old.value, "base64").toString("hex")).toBe(
        keystore.toString("hex"),
      );
    });
    await step("POST rollback to v1 brings the file back", async () => {
      expectOk(
        await app.api.post(`${secretPath(env.id, "KEYSTORE")}/rollback`, {
          version: 1,
        }),
      );
      const now = expectOk(await app.api.get(secretPath(env.id, "KEYSTORE")));
      expect(now.version).toBe(3);
      expect(now.file).toEqual(tag);
    });

    const other = await app.make.environment({ project, name: "staging" });
    await step(
      "POST copy carries the file to another environment",
      async () => {
        const copied = expectOk(
          await app.api.post(`${secretPath(other.id, "KEYSTORE")}/copy`, {
            from: env.id,
          }),
        );
        expect(copied.file).toEqual(tag);
      },
    );
    await step("POST copy-secrets with values carries it too", async () => {
      expectOk(
        await app.api.post(`/environments/${other.id}/copy-secrets`, {
          from: env.id,
          keys: ["TLS_CERT"],
          values: true,
        }),
      );
      const list = expectOk<any[]>(
        await app.api.get(`/environments/${other.id}/secrets`),
      );
      expect(list.find((s) => s.key === "TLS_CERT").file.name).toBe(
        "server.pem",
      );
    });
  },
);

test(
  "export and import treat file secrets the way the .env editors need",
  {
    tag: "@secrets",
    annotation: about(
      "An export says which entries are files, and ?files=exclude leaves them out. An import with keepFiles keeps the files a replace would delete and refuses an entry that names one. A plain replace still deletes them and lists them in fileKeys. An import can carry file tags.",
    ),
  },
  async () => {
    const project = await app.make.project();
    const env = await app.make.environment({ project });
    const plain = await app.make.secret(env, "API_KEY");
    const pem = `-----BEGIN CERTIFICATE-----\n${app.value()}\n`;
    await app.api.must(
      "PUT",
      secretPath(env.id, "TLS_CERT"),
      { value: pem, file: { name: "server.pem", encoding: "text" } },
      QUIET,
    );
    const base = `/environments/${env.id}/secrets`;

    await step(
      "POST export lists both and says TLS_CERT is a file",
      async () => {
        const full = expectOk(await app.api.post(`${base}/export`));
        expect(full.entries.map((e: any) => e.key)).toEqual([
          "API_KEY",
          "TLS_CERT",
        ]);
        expect(full.files).toEqual({
          TLS_CERT: {
            name: "server.pem",
            encoding: "text",
            size: Buffer.byteLength(pem),
          },
        });
      },
    );
    await step("POST export?files=exclude leaves the file out", async () => {
      const text = expectOk(await app.api.post(`${base}/export?files=exclude`));
      expect(text.entries).toEqual([{ key: "API_KEY", value: plain }]);
      expect(text.files).toEqual({});
    });

    const edited = [{ key: "API_KEY", value: app.value() }];
    const preview = await step(
      "POST import replace with keepFiles, as a dry run",
      async () =>
        expectOk(
          await app.api.post(`${base}/import`, {
            mode: "replace",
            dryRun: true,
            keepFiles: true,
            entries: edited,
          }),
        ),
    );
    await step("The file is not up for deletion", async () => {
      expect(preview.deletedKeys).toEqual([]);
      expect(preview.updatedKeys).toEqual(["API_KEY"]);
      expect(preview.fileKeys).toEqual([]);
    });
    await step("Applying it keeps TLS_CERT at version 1", async () => {
      expectOk(
        await app.api.post(`${base}/import`, {
          mode: "replace",
          keepFiles: true,
          entries: edited,
          expectedRevision: preview.revision,
        }),
      );
      const file = expectOk(await app.api.get(secretPath(env.id, "TLS_CERT")));
      expect(file.version).toBe(1);
      expect(file.file.name).toBe("server.pem");
    });
    await step("An entry that names the hidden file is 422", async () => {
      expectError(
        await app.api.post(`${base}/import`, {
          mode: "replace",
          dryRun: true,
          keepFiles: true,
          entries: [{ key: "TLS_CERT", value: app.value() }],
        }),
        422,
        "SECRET_IS_FILE",
      );
    });
    await step(
      "A plain replace would delete the file and says so in fileKeys",
      async () => {
        const plainPreview = expectOk(
          await app.api.post(`${base}/import`, {
            mode: "replace",
            dryRun: true,
            entries: edited,
          }),
        );
        expect(plainPreview.deletedKeys).toEqual(["TLS_CERT"]);
        expect(plainPreview.fileKeys).toEqual(["TLS_CERT"]);
      },
    );

    const target = await app.make.environment({ project, name: "staging" });
    const keystore = Buffer.from([1, 0, 255, 254]).toString("base64");
    await step("POST import with a files map stores the tags", async () => {
      expectOk(
        await app.api.post(`/environments/${target.id}/secrets/import`, {
          mode: "merge",
          entries: [
            { key: "KEYSTORE", value: keystore },
            { key: "PLAIN", value: app.value() },
          ],
          files: { KEYSTORE: { name: "release.jks", encoding: "base64" } },
        }),
      );
      const list = expectOk<any[]>(
        await app.api.get(`/environments/${target.id}/secrets`),
      );
      expect(list.find((s) => s.key === "KEYSTORE").file).toEqual({
        name: "release.jks",
        encoding: "base64",
        size: 4,
      });
      expect(list.find((s) => s.key === "PLAIN")).not.toHaveProperty("file");
    });
    await step("A tag for a key that isn't in the import is 422", async () => {
      expectError(
        await app.api.post(`/environments/${target.id}/secrets/import`, {
          mode: "merge",
          entries: [{ key: "PLAIN", value: app.value() }],
          files: { MISSING: { name: "a.pem", encoding: "text" } },
        }),
        422,
        "SECRET_FILE_INVALID",
      );
    });
  },
);
