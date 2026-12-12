import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { nextTick, ref } from "vue";
import { cacheContents, freshPinia } from "~/tests/pinia";
import {
  REVEAL_SECONDS,
  useSecretsPanelController,
} from "./SecretsPanel.controller";
import { useReauthentication } from "~/composable";
import * as secretsApi from "~/services/secrets.api";
import * as authApi from "~/services/auth.api";
import { ApiError } from "~/services/http.client";
import { mountController } from "~/tests/mount-controller";
import { useAuthStore } from "~/stores/auth.store";

vi.mock("~/services/secrets.api");
vi.mock("~/services/auth.api");
const saveBlob = vi.hoisted(() => vi.fn());
vi.mock("~/utils/download", () => ({ saveBlob }));

beforeEach(() => {
  freshPinia();
  useReauthentication().dismiss();
  vi.mocked(secretsApi.listSecrets).mockReset();
  vi.mocked(secretsApi.setSecret).mockReset();
  vi.mocked(secretsApi.generateSecret).mockReset();
  vi.mocked(secretsApi.deleteSecret).mockReset();
  vi.mocked(secretsApi.revealSecret).mockReset();
  vi.mocked(secretsApi.getEnvLayout).mockReset();
  vi.mocked(secretsApi.exportSecrets).mockReset();
  vi.mocked(secretsApi.importSecrets).mockReset();
  vi.mocked(secretsApi.listSecrets).mockResolvedValue([]);
  vi.mocked(authApi.reauthenticate).mockReset();
  saveBlob.mockReset();
});

// Tests replace the clipboard and execCommand on the shared globals, so a
// blocked copy left over from one test would block every later copy.
const clipboardDescriptor = Object.getOwnPropertyDescriptor(
  navigator,
  "clipboard",
);
const execCommandDescriptor = Object.getOwnPropertyDescriptor(
  document,
  "execCommand",
);
afterEach(() => {
  for (const [target, name, descriptor] of [
    [navigator, "clipboard", clipboardDescriptor],
    [document, "execCommand", execCommandDescriptor],
  ] as const) {
    if (descriptor) Object.defineProperty(target, name, descriptor);
    else Reflect.deleteProperty(target, name);
  }
});

const metadata = {
  key: "DATABASE_URL",
  version: 2,
  createdAt: "2026-08-28T00:00:00Z",
  updatedAt: "2026-08-28T00:00:00Z",
};

function makeController(environmentId = "env_1") {
  return mountController(() => useSecretsPanelController(ref(environmentId)))
    .controller;
}

/** A certificate stored from a file, as the listing describes it. */
const certificate = {
  key: "TLS_CERT",
  version: 1,
  createdAt: "2026-08-28T00:00:00Z",
  updatedAt: "2026-08-28T00:00:00Z",
  file: { name: "server.pem", encoding: "text" as const, size: 1740 },
};

const storedLayout = "# app\nDATABASE_URL=\nAPI_KEY=\n";
const exported = {
  revision: "revision-1",
  envLayout: storedLayout,
  entries: [
    { key: "DATABASE_URL", value: "postgres://secret" },
    { key: "API_KEY", value: "k-123" },
  ],
};

function mockEditorLoad(): void {
  vi.mocked(secretsApi.getEnvLayout).mockResolvedValue({
    layout: storedLayout,
  });
  vi.mocked(secretsApi.exportSecrets).mockResolvedValue(exported);
}

describe("useSecretsPanelController", () => {
  it("ignores an older environment response that resolves last", async () => {
    let resolveFirst!: (value: (typeof metadata)[]) => void;
    let resolveSecond!: (value: (typeof metadata)[]) => void;
    vi.mocked(secretsApi.listSecrets)
      .mockReturnValueOnce(new Promise((resolve) => (resolveFirst = resolve)))
      .mockReturnValueOnce(new Promise((resolve) => (resolveSecond = resolve)));
    const environmentId = ref("env_1");
    const c = mountController(() =>
      useSecretsPanelController(environmentId),
    ).controller;
    environmentId.value = "env_2";
    await nextTick();
    const current = { ...metadata, key: "CURRENT" };
    resolveSecond([current]);
    await vi.waitFor(() => expect(c.secrets.value).toEqual([current]));
    resolveFirst([{ ...metadata, key: "STALE" }]);
    await nextTick();
    expect(c.secrets.value).toEqual([current]);
    expect(c.loading.value).toBe(false);
  });

  it("drops the old environment's rows as soon as it changes", async () => {
    vi.mocked(secretsApi.listSecrets)
      .mockResolvedValueOnce([metadata])
      .mockReturnValueOnce(new Promise(() => {}));
    const environmentId = ref("env_1");
    const c = mountController(() =>
      useSecretsPanelController(environmentId),
    ).controller;
    await vi.waitFor(() => expect(c.secrets.value).toEqual([metadata]));

    environmentId.value = "env_2";
    await nextTick();

    expect(c.secrets.value).toBeNull();
  });

  it("shows an environment opened before at once, with no new request", async () => {
    vi.mocked(secretsApi.listSecrets).mockResolvedValue([metadata]);
    const first = mountController(() =>
      useSecretsPanelController(ref("env_1")),
    );
    await vi.waitFor(() =>
      expect(first.controller.secrets.value).toEqual([metadata]),
    );
    first.unmount();

    const again = makeController();

    expect(again.secrets.value).toEqual([metadata]);
    await nextTick();
    expect(secretsApi.listSecrets).toHaveBeenCalledTimes(1);
  });

  it("surfaces listing failures", async () => {
    vi.mocked(secretsApi.listSecrets).mockRejectedValueOnce(new Error("down"));
    const c = makeController();
    await vi.waitFor(() =>
      expect(c.loadError.value).toBe("Could not load secrets."),
    );
  });

  it("reveal shows the plaintext and auto-hides after 30s", async () => {
    vi.useFakeTimers();
    try {
      vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
        key: "DATABASE_URL",
        value: "postgres://secret",
        version: 2,
      });
      const c = makeController();
      await c.reveal("DATABASE_URL");
      expect(c.revealedKey.value).toBe("DATABASE_URL");
      expect(c.revealedValue.value).toBe("postgres://secret");
      expect(c.revealedValue.value).not.toContain("undefined");
      expect(c.revealedFile.value).toBeNull();
      // The plaintext lives in this controller only, never in the cache.
      expect(cacheContents()).not.toContain("postgres://secret");

      await vi.advanceTimersByTimeAsync((REVEAL_SECONDS - 1) * 1000);
      expect(c.revealedKey.value).toBe("DATABASE_URL");
      await vi.advanceTimersByTimeAsync(1000);
      expect(c.revealedKey.value).toBeNull();
      expect(c.revealedValue.value).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  const storedWithReference = {
    key: "DATABASE_URL",
    value: "postgres://${DB_USER}@db",
    version: 2,
  };
  const filledIn = { ...storedWithReference, value: "postgres://app@db" };

  /** Reveals DATABASE_URL as stored; the next reveal answers filled in. */
  async function revealedWithReference() {
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce(storedWithReference)
      .mockResolvedValueOnce(filledIn);
    const c = makeController();
    await c.reveal("DATABASE_URL");
    return c;
  }

  it("fills in references with a second reveal", async () => {
    const c = await revealedWithReference();

    await c.setShowReferences(true);

    expect(secretsApi.revealSecret).toHaveBeenLastCalledWith(
      "env_1",
      "DATABASE_URL",
      { resolve: true },
    );
    expect(c.showReferences.value).toBe(true);
    expect(c.revealedResolved.value).toEqual({
      value: "postgres://app@db",
      unfilled: [],
    });
    expect(c.revealedValue.value).toBe("postgres://${DB_USER}@db");
  });

  it("keeps why each reference stays as written", async () => {
    const unfilled = [
      {
        reference: "${DB_HOST}",
        reason: "loop" as const,
        keys: ["DB_HOST", "DATABASE_URL"],
      },
    ];
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce(storedWithReference)
      .mockResolvedValueOnce({
        ...storedWithReference,
        value: "postgres://${DB_HOST}",
        unfilled,
      });
    const c = makeController();
    await c.reveal("DATABASE_URL");

    await c.setShowReferences(true);

    expect(c.revealedResolved.value?.unfilled).toEqual(unfilled);
  });

  it("keeps the countdown running while references are filled in", async () => {
    vi.useFakeTimers();
    try {
      const c = await revealedWithReference();
      await vi.advanceTimersByTimeAsync(5000);

      await c.setShowReferences(true);

      expect(c.revealCountdown.value).toBe("25s");
    } finally {
      vi.useRealTimers();
    }
  });

  it("asks the server once when references are flipped back and forth", async () => {
    const c = await revealedWithReference();
    await c.setShowReferences(true);

    await c.setShowReferences(false);
    await c.setShowReferences(true);

    expect(secretsApi.revealSecret).toHaveBeenCalledTimes(2);
  });

  it("forgets the filled-in value when the value is hidden", async () => {
    const c = await revealedWithReference();
    await c.setShowReferences(true);

    c.hideRevealed();

    expect(c.revealedResolved.value).toBeNull();
    expect(c.showReferences.value).toBe(false);
  });

  it("asks nothing more on a second click while the filled-in value is on its way", async () => {
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce(storedWithReference)
      .mockReturnValueOnce(new Promise(() => {}));
    const c = makeController();
    await c.reveal("DATABASE_URL");
    void c.setShowReferences(true);

    await c.setShowReferences(true);

    expect(secretsApi.revealSecret).toHaveBeenCalledTimes(2);
  });

  it("marks the key as revealing until its value arrives", async () => {
    let answer!: (value: secretsApi.RevealedSecret) => void;
    vi.mocked(secretsApi.revealSecret).mockReturnValueOnce(
      new Promise((resolve) => (answer = resolve)),
    );
    const c = makeController();
    const pending = c.reveal("DATABASE_URL");
    expect(c.revealingKey.value).toBe("DATABASE_URL");

    answer(storedWithReference);
    await pending;

    expect(c.revealingKey.value).toBeNull();
  });

  it.each(["copyValue", "downloadFile"] as const)(
    "marks the key as loading while %s reads its value",
    async (action) => {
      vi.mocked(secretsApi.revealSecret).mockReturnValueOnce(
        new Promise(() => {}),
      );
      const c = makeController();

      void c[action]("TLS_CERT");

      expect(c.revealingKey.value).toBe("TLS_CERT");
    },
  );

  it("stops marking the key as revealing when the reveal fails", async () => {
    vi.mocked(secretsApi.revealSecret).mockRejectedValueOnce(new Error("down"));
    const c = makeController();

    await c.reveal("DATABASE_URL");

    expect(c.revealingKey.value).toBeNull();
  });

  it("marks nothing as revealing while the password is asked for", async () => {
    vi.mocked(secretsApi.revealSecret).mockRejectedValueOnce(
      new ApiError(403, { RECENT_AUTHENTICATION_REQUIRED: "confirm" }),
    );
    const c = makeController();

    void c.reveal("DATABASE_URL");
    await vi.waitFor(() =>
      expect(useReauthentication().isOpen.value).toBe(true),
    );

    expect(c.revealingKey.value).toBeNull();
  });

  it("drops the revealing mark when the environment changes", async () => {
    vi.mocked(secretsApi.revealSecret).mockReturnValueOnce(
      new Promise(() => {}),
    );
    const environmentId = ref("env_1");
    const c = mountController(() =>
      useSecretsPanelController(environmentId),
    ).controller;
    void c.reveal("DATABASE_URL");

    environmentId.value = "env_2";
    await nextTick();

    expect(c.revealingKey.value).toBeNull();
  });

  it("marks references as filling in until the filled-in value arrives", async () => {
    let answer!: (value: secretsApi.RevealedSecret) => void;
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce(storedWithReference)
      .mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    const c = makeController();
    await c.reveal("DATABASE_URL");
    const pending = c.setShowReferences(true);
    expect(c.resolvingReferences.value).toBe(true);

    answer(filledIn);
    await pending;

    expect(c.resolvingReferences.value).toBe(false);
  });

  it("drops a filled-in value that arrives after the reveal was hidden", async () => {
    let answer!: (value: secretsApi.RevealedSecret) => void;
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce(storedWithReference)
      .mockReturnValueOnce(new Promise((resolve) => (answer = resolve)))
      .mockResolvedValueOnce(storedWithReference);
    const c = makeController();
    await c.reveal("DATABASE_URL");
    const pending = c.setShowReferences(true);

    c.hideRevealed();
    await c.reveal("DATABASE_URL");
    answer(filledIn);
    await pending;

    expect(c.revealedResolved.value).toBeNull();
    expect(c.showReferences.value).toBe(false);
  });

  it("drops revealed plaintext when the panel unmounts", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "DATABASE_URL",
      value: "postgres://secret",
      version: 2,
    });
    const { controller, unmount } = mountController(() =>
      useSecretsPanelController(ref("env_1")),
    );
    await controller.reveal("DATABASE_URL");
    expect(controller.revealedValue.value).toBe("postgres://secret");

    unmount();

    expect(controller.revealedKey.value).toBeNull();
    expect(controller.revealedValue.value).toBeNull();
  });

  it("parks reveal behind reauthentication and completes after confirming", async () => {
    vi.mocked(secretsApi.revealSecret)
      .mockRejectedValueOnce(
        new ApiError(403, {
          RECENT_AUTHENTICATION_REQUIRED: "confirm password",
        }),
      )
      .mockResolvedValueOnce({
        key: "DATABASE_URL",
        value: "postgres://secret",
        version: 2,
      });
    const c = makeController();
    const reveal = c.reveal("DATABASE_URL");
    await vi.waitFor(() =>
      expect(secretsApi.revealSecret).toHaveBeenCalledTimes(1),
    );
    // Parked: nothing revealed yet, exactly one attempted call.
    expect(c.revealedKey.value).toBeNull();
    expect(secretsApi.revealSecret).toHaveBeenCalledTimes(1);

    // Confirming the password re-runs the parked action exactly once.
    vi.mocked(authApi.reauthenticate).mockResolvedValueOnce();
    const reauth = useReauthentication();
    const ok = await reauth.submit("correct-password");
    await reveal;
    expect(ok).toBe(true);
    expect(secretsApi.revealSecret).toHaveBeenCalledTimes(2);
    expect(c.revealedKey.value).toBe("DATABASE_URL");
    expect(c.revealedValue.value).toBe("postgres://secret");
  });

  it("shows no save error behind the session-expired dialog", async () => {
    vi.mocked(secretsApi.setSecret).mockRejectedValue(
      new ApiError(401, { UNAUTHORIZED: "Sign in again." }),
    );
    const c = makeController();
    useAuthStore().sessionExpired = true;
    await expect(
      c.setSecret("DATABASE_URL", "new-value"),
    ).rejects.toBeInstanceOf(ApiError);
    expect(c.actionError.value).toBeNull();

    useAuthStore().sessionExpired = false;
    await expect(
      c.setSecret("DATABASE_URL", "new-value"),
    ).rejects.toBeInstanceOf(ApiError);
    expect(c.actionError.value).toBe("Could not save the secret.");
  });

  it("setSecret saves and reloads", async () => {
    const saved = { ...metadata, version: 3 };
    vi.mocked(secretsApi.listSecrets)
      .mockResolvedValueOnce([metadata])
      .mockResolvedValue([saved]);
    vi.mocked(secretsApi.setSecret).mockResolvedValueOnce(saved);
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toEqual([metadata]));

    await c.setSecret("DATABASE_URL", "new-value");

    expect(secretsApi.setSecret).toHaveBeenCalledWith(
      "env_1",
      "DATABASE_URL",
      "new-value",
    );
    await vi.waitFor(() => expect(c.secrets.value).toEqual([saved]));
  });

  it("generateSecret asks for the kind and reloads", async () => {
    const saved = { ...metadata, version: 3 };
    vi.mocked(secretsApi.listSecrets)
      .mockResolvedValueOnce([metadata])
      .mockResolvedValue([saved]);
    vi.mocked(secretsApi.generateSecret).mockResolvedValueOnce(saved);
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toEqual([metadata]));

    await c.generateSecret("DATABASE_URL", { format: "hex", bytes: 32 });

    expect(secretsApi.generateSecret).toHaveBeenCalledWith(
      "env_1",
      "DATABASE_URL",
      { format: "hex", bytes: 32 },
    );
    await vi.waitFor(() => expect(c.secrets.value).toEqual([saved]));
  });

  it("setSecret sends the file tag with a value that came from a file", async () => {
    vi.mocked(secretsApi.setSecret).mockResolvedValueOnce(certificate);
    const c = makeController();

    await c.setSecret("TLS_CERT", "-----BEGIN CERTIFICATE-----\n", {
      name: "server.pem",
      encoding: "text",
    });

    expect(secretsApi.setSecret).toHaveBeenCalledWith(
      "env_1",
      "TLS_CERT",
      "-----BEGIN CERTIFICATE-----\n",
      { file: { name: "server.pem", encoding: "text" } },
    );
  });

  /** Reveals TLS_CERT, a text file. */
  async function revealedCertificate() {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "TLS_CERT",
      value: "-----BEGIN CERTIFICATE-----\n",
      version: 1,
      file: certificate.file,
    });
    const c = makeController();
    await c.reveal("TLS_CERT");
    return c;
  }

  it("reveals a file with its tag", async () => {
    const c = await revealedCertificate();

    expect(c.revealedFile.value).toEqual(certificate.file);
  });

  it("downloads a revealed file under its name without reading it again", async () => {
    const c = await revealedCertificate();

    c.downloadRevealed();

    expect(secretsApi.revealSecret).toHaveBeenCalledTimes(1);
    const [blob, name] = saveBlob.mock.calls[0] as [Blob, string];
    expect(name).toBe("server.pem");
    expect(await blob.text()).toBe("-----BEGIN CERTIFICATE-----\n");
  });

  it("drops the value and its file tag when hidden", async () => {
    const c = await revealedCertificate();

    c.hideRevealed();

    expect(c.revealedValue.value).toBeNull();
    expect(c.revealedFile.value).toBeNull();
  });

  it("downloads a binary file decoded, under its own name, without showing it", async () => {
    const bytes = [0xfe, 0xed, 0xfe, 0xed, 0x00, 0x02];
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "ANDROID_KEYSTORE",
      value: btoa(String.fromCharCode(...bytes)),
      version: 1,
      file: { name: "release.jks", encoding: "base64", size: bytes.length },
    });
    const c = makeController();

    await c.downloadFile("ANDROID_KEYSTORE");

    expect(saveBlob).toHaveBeenCalledTimes(1);
    const [blob, name] = saveBlob.mock.calls[0] as [Blob, string];
    expect(name).toBe("release.jks");
    expect(Array.from(new Uint8Array(await blob.arrayBuffer()))).toEqual(bytes);
    expect(c.revealedKey.value).toBeNull();
    expect(c.actionError.value).toBeNull();
  });

  it("says so when a download fails", async () => {
    vi.mocked(secretsApi.revealSecret).mockRejectedValueOnce(new Error("down"));
    const c = makeController();

    await c.downloadFile("ANDROID_KEYSTORE");

    expect(saveBlob).not.toHaveBeenCalled();
    expect(c.actionError.value).toBe("Could not download the file.");
  });

  it("deleteSecret clears a revealed value for the same key", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "A",
      value: "v",
      version: 1,
    });
    vi.mocked(secretsApi.deleteSecret).mockResolvedValueOnce();
    const c = makeController();
    await c.reveal("A");
    expect(c.revealedKey.value).toBe("A");
    await c.deleteSecret("A");
    expect(c.revealedKey.value).toBeNull();
  });

  it("setSecret clears a revealed value for the same key", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "A",
      value: "old",
      version: 1,
    });
    vi.mocked(secretsApi.setSecret).mockResolvedValueOnce({
      ...metadata,
      key: "A",
      version: 2,
    });
    const c = makeController();
    await c.reveal("A");
    await c.setSecret("A", "new");
    expect(c.revealedKey.value).toBeNull();
  });

  it("generateSecret clears a revealed value for the same key", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "A",
      value: "old",
      version: 1,
    });
    vi.mocked(secretsApi.generateSecret).mockResolvedValueOnce({
      ...metadata,
      key: "A",
      version: 2,
    });
    const c = makeController();
    await c.reveal("A");
    await c.generateSecret("A", { format: "hex", bytes: 32 });
    expect(c.revealedKey.value).toBeNull();
  });

  it("reports a failed generate and rethrows it", async () => {
    vi.mocked(secretsApi.generateSecret).mockRejectedValueOnce(new Error("x"));
    const c = makeController();
    await expect(
      c.generateSecret("A", { format: "hex", bytes: 32 }),
    ).rejects.toThrow("x");
    expect(c.actionError.value).toBe("Could not save the secret.");
  });
});

describe("useSecretsPanelController — filter and copy", () => {
  it("filters keys without asking the server again", async () => {
    vi.mocked(secretsApi.listSecrets).mockResolvedValue([
      metadata,
      { ...metadata, key: "API_KEY" },
    ]);
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toHaveLength(2));

    c.filter.value = "  api ";

    expect(c.visibleSecrets.value?.map((secret) => secret.key)).toEqual([
      "API_KEY",
    ]);
    expect(secretsApi.listSecrets).toHaveBeenCalledTimes(1);
  });

  it("copies a value without showing it", async () => {
    const writeText = vi.fn(async () => undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
    vi.mocked(secretsApi.revealSecret).mockResolvedValue({
      key: "DATABASE_URL",
      value: "postgres://secret",
      version: 2,
    });
    const c = makeController();

    await c.copyValue("DATABASE_URL");

    expect(writeText).toHaveBeenCalledWith("postgres://secret");
    expect(c.copiedKey.value).toBe("DATABASE_URL");
    expect(c.revealedValue.value).toBeNull();
    expect(cacheContents()).not.toContain("postgres://secret");
  });

  it("says so when the browser blocks the copy", async () => {
    Object.defineProperty(navigator, "clipboard", {
      value: {
        writeText: vi.fn(async () => {
          throw new Error("denied");
        }),
      },
      configurable: true,
    });
    Object.defineProperty(document, "execCommand", {
      value: vi.fn(() => false),
      configurable: true,
    });
    vi.mocked(secretsApi.revealSecret).mockResolvedValue({
      key: "DATABASE_URL",
      value: "postgres://secret",
      version: 2,
    });
    const c = makeController();

    await c.copyValue("DATABASE_URL");

    expect(c.copiedKey.value).toBeNull();
    expect(c.actionError.value).toBe(
      "The browser blocked the copy. Reveal the value and copy it from there.",
    );
  });
});

describe("useSecretsPanelController — .env editor", () => {
  it("openEditor merges the stored layout with the revealed values", async () => {
    mockEditorLoad();
    const c = makeController();
    const opening = c.openEditor();
    await vi.waitFor(() =>
      expect(secretsApi.exportSecrets).toHaveBeenCalledTimes(1),
    );
    await opening;
    expect(c.editorOpen.value).toBe(true);
    // The editor asks for text secrets only.
    expect(secretsApi.exportSecrets).toHaveBeenCalledWith("env_1", {
      files: "exclude",
    });
    expect(c.editorContent.value).toBe(
      "# app\nDATABASE_URL=postgres://secret\nAPI_KEY=k-123\n",
    );
    expect(c.editorHiddenFiles.value).toEqual([]);
    expect(c.editorDirty.value).toBe(false);
    expect(cacheContents()).not.toContain("postgres://secret");
    expect(cacheContents()).not.toContain("k-123");
  });

  it("openEditor generates a fresh layout when none is stored", async () => {
    vi.mocked(secretsApi.getEnvLayout).mockResolvedValueOnce({ layout: null });
    vi.mocked(secretsApi.exportSecrets).mockResolvedValueOnce(exported);
    const c = makeController();
    await c.openEditor();
    expect(c.editorContent.value).toBe(
      "DATABASE_URL=postgres://secret\nAPI_KEY=k-123",
    );
  });

  it("openEditor leaves file secrets out, even one whose key still has a layout slot", async () => {
    vi.mocked(secretsApi.listSecrets).mockResolvedValue([
      metadata,
      certificate,
    ]);
    // TLS_CERT was plain text when this layout was saved.
    vi.mocked(secretsApi.getEnvLayout).mockResolvedValue({
      layout: "# app\nDATABASE_URL=\nTLS_CERT=\n",
    });
    vi.mocked(secretsApi.exportSecrets).mockResolvedValue({
      revision: "revision-1",
      envLayout: null,
      entries: [{ key: "DATABASE_URL", value: "postgres://secret" }],
    });
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toHaveLength(2));

    await c.openEditor();

    expect(c.editorContent.value).toBe(
      "# app\nDATABASE_URL=postgres://secret\n",
    );
    expect(c.editorHiddenFiles.value).toEqual(["TLS_CERT"]);
  });

  it("openEditor surfaces load failures and leaves the buffer empty", async () => {
    vi.mocked(secretsApi.getEnvLayout).mockRejectedValueOnce(new Error("down"));
    const c = makeController();
    await c.openEditor();
    expect(c.editorLoadError.value).toBe(
      "Could not load the secrets for editing.",
    );
    expect(c.editorContent.value).toBeNull();
  });

  it("parks the editor load behind reauthentication and completes after confirming", async () => {
    vi.mocked(secretsApi.getEnvLayout).mockResolvedValue({
      layout: storedLayout,
    });
    vi.mocked(secretsApi.exportSecrets)
      .mockRejectedValueOnce(
        new ApiError(403, {
          RECENT_AUTHENTICATION_REQUIRED: "confirm password",
        }),
      )
      .mockResolvedValueOnce(exported);
    const c = makeController();
    const opening = c.openEditor();
    await vi.waitFor(() =>
      expect(secretsApi.exportSecrets).toHaveBeenCalledTimes(1),
    );
    // Parked: nothing loaded yet, exactly one attempted export.
    expect(c.editorContent.value).toBeNull();
    expect(c.editorAwaitingReauth.value).toBe(true);
    expect(secretsApi.exportSecrets).toHaveBeenCalledTimes(1);

    // Confirming the password re-runs the parked load exactly once.
    vi.mocked(authApi.reauthenticate).mockResolvedValueOnce();
    const reauth = useReauthentication();
    const ok = await reauth.submit("correct-password");
    await opening;
    expect(ok).toBe(true);
    expect(secretsApi.exportSecrets).toHaveBeenCalledTimes(2);
    expect(c.editorContent.value).toBe(
      "# app\nDATABASE_URL=postgres://secret\nAPI_KEY=k-123\n",
    );
    expect(c.editorAwaitingReauth.value).toBe(false);
  });

  it("closeEditor wipes the plaintext buffer", async () => {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    c.closeEditor();
    expect(c.editorOpen.value).toBe(false);
    expect(c.editorContent.value).toBeNull();
  });

  it("changing the environment wipes the editor buffer", async () => {
    const environmentId = ref("env_1");
    const c = mountController(() =>
      useSecretsPanelController(environmentId),
    ).controller;
    mockEditorLoad();
    await c.openEditor();
    expect(c.editorContent.value).not.toBeNull();
    environmentId.value = "env_2";
    await vi.waitFor(() => expect(c.editorContent.value).toBeNull());
    expect(c.editorOpen.value).toBe(false);
  });
});

describe("useSecretsPanelController — .env editor save flow", () => {
  it("saveDraft is blocked while the buffer has issues", async () => {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    c.editorContent.value = "# broken\n1BAD=x\n";
    expect(c.editorIssues.value).toHaveLength(1);
    expect(c.editorCanSave.value).toBe(false);
    expect(await c.saveDraft()).toBe(false);
    expect(secretsApi.importSecrets).not.toHaveBeenCalled();
  });

  it("saveDraft is blocked by a typed key that belongs to a hidden file secret", async () => {
    vi.mocked(secretsApi.listSecrets).mockResolvedValue([
      metadata,
      certificate,
    ]);
    mockEditorLoad();
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toHaveLength(2));
    await c.openEditor();

    c.editorContent.value = "# app\nDATABASE_URL=x\nTLS_CERT=typed\n";

    expect(c.editorIssues.value).toEqual([
      { line: 3, message: "TLS_CERT is a file secret. Change it in Table." },
    ]);
    expect(c.editorCanSave.value).toBe(false);
    expect(await c.saveDraft()).toBe(false);
    expect(secretsApi.importSecrets).not.toHaveBeenCalled();
  });

  it("saveDraft is blocked while the buffer is clean", async () => {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    expect(c.editorDirty.value).toBe(false);
    expect(c.editorCanSave.value).toBe(false);
    expect(await c.saveDraft()).toBe(false);
    expect(secretsApi.importSecrets).not.toHaveBeenCalled();
  });

  it("saveDraft dry-runs and applyDraft submits replace mode with a value-free layout", async () => {
    mockEditorLoad();
    vi.mocked(secretsApi.importSecrets)
      .mockResolvedValueOnce({
        addedKeys: ["DATABASE_URL"],
        updatedKeys: [],
        unchangedKeys: ["API_KEY"],
        deletedKeys: [],
        dryRun: true,
        revision: "rev-1",
      })
      .mockResolvedValueOnce({
        addedKeys: ["DATABASE_URL"],
        updatedKeys: [],
        unchangedKeys: ["API_KEY"],
        deletedKeys: [],
        dryRun: false,
        revision: "rev-2",
      });
    const c = makeController();
    await c.openEditor();
    c.editorContent.value = "# app\nDATABASE_URL=new-value\nAPI_KEY=k-123\n";
    expect(await c.saveDraft()).toBe(true);
    expect(secretsApi.importSecrets).toHaveBeenNthCalledWith(
      1,
      "env_1",
      {
        mode: "replace",
        dryRun: true,
        // The editor never shows file secrets, so the server must keep them.
        keepFiles: true,
        entries: [
          { key: "DATABASE_URL", value: "new-value" },
          { key: "API_KEY", value: "k-123" },
        ],
      },
      expect.any(AbortSignal),
    );
    expect(c.editorDiff.value?.dryRun).toBe(true);

    expect(await c.applyDraft()).toBe(true);
    expect(secretsApi.importSecrets).toHaveBeenNthCalledWith(
      2,
      "env_1",
      {
        mode: "replace",
        dryRun: false,
        keepFiles: true,
        entries: [
          { key: "DATABASE_URL", value: "new-value" },
          { key: "API_KEY", value: "k-123" },
        ],
        envLayout: "# app\nDATABASE_URL=\nAPI_KEY=\n",
        expectedRevision: "rev-1",
      },
      expect.any(AbortSignal),
    );
    expect(c.editorDirty.value).toBe(false);
    expect(c.editorDiff.value).toBeNull();
  });

  it("applyDraft failures keep the diff pending and report the error", async () => {
    mockEditorLoad();
    const preview = {
      addedKeys: [],
      updatedKeys: ["DATABASE_URL"],
      unchangedKeys: [],
      deletedKeys: [],
      dryRun: true,
      revision: "rev-1",
    };
    vi.mocked(secretsApi.importSecrets)
      .mockResolvedValueOnce(preview)
      .mockRejectedValueOnce(new Error("down"));
    const c = makeController();
    await c.openEditor();
    c.editorContent.value = "DATABASE_URL=x\n";
    expect(await c.saveDraft()).toBe(true);
    expect(await c.applyDraft()).toBe(false);
    expect(c.editorError.value).toBe(
      "The changes could not be saved. Nothing may have changed — review and try again.",
    );
    expect(c.editorDiff.value).toEqual(preview);
    expect(c.editorDirty.value).toBe(true);
  });

  it("discardDraft reverts to the baseline", async () => {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    c.editorContent.value = "DATABASE_URL=changed\n";
    expect(c.editorDirty.value).toBe(true);
    c.discardDraft();
    expect(c.editorContent.value).toBe(
      "# app\nDATABASE_URL=postgres://secret\nAPI_KEY=k-123\n",
    );
    expect(c.editorDirty.value).toBe(false);
  });

  it("backToEditing returns from the confirmation summary", async () => {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    c.editorDiff.value = {
      addedKeys: [],
      updatedKeys: [],
      unchangedKeys: [],
      deletedKeys: [],
      dryRun: true,
      revision: "rev-1",
    };
    c.backToEditing();
    expect(c.editorDiff.value).toBeNull();
    expect(c.editorContent.value).not.toBeNull();
  });
});

describe("editor import password confirmation", () => {
  const preview = {
    addedKeys: [],
    updatedKeys: ["DATABASE_URL"],
    unchangedKeys: [],
    deletedKeys: [],
    dryRun: true,
    revision: "rev-1",
  };
  const challenge = () =>
    new ApiError(403, { RECENT_AUTHENTICATION_REQUIRED: "Confirm password." });

  it.each([true, false])(
    "retries a captured editor request with dryRun=%s",
    async (dryRun) => {
      mockEditorLoad();
      const c = makeController();
      await c.openEditor();
      c.editorContent.value = "DATABASE_URL=changed\n";
      c.editorDiff.value = dryRun ? null : preview;
      vi.mocked(secretsApi.importSecrets)
        .mockRejectedValueOnce(challenge())
        .mockResolvedValueOnce(preview);
      const saving = dryRun ? c.saveDraft() : c.applyDraft();
      await vi.waitFor(() =>
        expect(secretsApi.importSecrets).toHaveBeenCalledTimes(1),
      );
      expect(await (dryRun ? c.saveDraft() : c.applyDraft())).toBe(false);
      vi.mocked(authApi.reauthenticate).mockResolvedValueOnce();
      await useReauthentication().submit("fixture-password");
      expect(await saving).toBe(true);
      const calls = vi.mocked(secretsApi.importSecrets).mock.calls;
      expect(calls[1]).toEqual(calls[0]);
      expect(calls[1]?.[1].dryRun).toBe(dryRun);
      expect(c.editorSaving.value).toBe(false);
    },
  );

  it.each(["close", "change", "environment", "unmount", "dismiss", "back"])(
    "cancels a pending editor apply on %s",
    async (action) => {
      mockEditorLoad();
      const environment = ref("env_1");
      const { controller: c, unmount } = mountController(() =>
        useSecretsPanelController(environment),
      );
      await c.openEditor();
      c.editorContent.value = "DATABASE_URL=changed\n";
      c.editorDiff.value = preview;
      vi.mocked(secretsApi.importSecrets).mockRejectedValueOnce(challenge());
      const saving = c.applyDraft();
      await vi.waitFor(() =>
        expect(secretsApi.importSecrets).toHaveBeenCalledTimes(1),
      );
      await nextTick();
      if (action === "close") c.closeEditor();
      if (action === "change")
        c.editorContent.value = "DATABASE_URL=different\n";
      if (action === "environment") {
        environment.value = "env_2";
        await nextTick();
      }
      if (action === "unmount") unmount();
      if (action === "dismiss") useReauthentication().dismiss();
      if (action === "back") c.backToEditing();
      expect(await saving).toBe(false);
      vi.mocked(authApi.reauthenticate).mockResolvedValueOnce();
      await useReauthentication().submit("fixture-password");
      expect(secretsApi.importSecrets).toHaveBeenCalledTimes(1);
      expect(c.editorError.value).toBeNull();
    },
  );

  it("discards a stale preview after password confirmation", async () => {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    c.editorContent.value = "DATABASE_URL=changed\n";
    c.editorDiff.value = preview;
    vi.mocked(secretsApi.importSecrets)
      .mockRejectedValueOnce(challenge())
      .mockRejectedValueOnce(
        new ApiError(409, { IMPORT_PREVIEW_STALE: "Changed." }),
      );
    const saving = c.applyDraft();
    await vi.waitFor(() =>
      expect(secretsApi.importSecrets).toHaveBeenCalledTimes(1),
    );
    vi.mocked(authApi.reauthenticate).mockResolvedValueOnce();
    await useReauthentication().submit("fixture-password");
    expect(await saving).toBe(false);
    expect(c.editorDiff.value).toBeNull();
    expect(c.editorDirty.value).toBe(true);
    expect(c.editorError.value).toBe(
      "The secrets changed. Preview your changes again.",
    );
  });
});

describe("useSecretsPanelController — error paths", () => {
  type Controller = ReturnType<typeof makeController>;
  it.each([
    [
      "a key the server refuses",
      (c: Controller) => {
        vi.mocked(secretsApi.setSecret).mockRejectedValueOnce(
          new ApiError(400, { REQUEST_INVALID: "bad" }),
        );
        return c.setSecret("1BAD", "x").catch(() => undefined);
      },
      /cannot start with a number/,
    ],
    [
      "a server it can't reach",
      (c: Controller) => {
        vi.mocked(secretsApi.revealSecret).mockRejectedValueOnce(
          new ApiError(0, {}),
        );
        return c.reveal("DATABASE_URL");
      },
      /^Cannot reach the Dopbase server\.$/,
    ],
    [
      "a copy that fails",
      (c: Controller) => {
        vi.mocked(secretsApi.revealSecret).mockRejectedValueOnce(
          new Error("x"),
        );
        return c.copyValue("DATABASE_URL");
      },
      /^Could not copy the secret\.$/,
    ],
  ])("names %s", async (_case, act, message) => {
    const c = makeController();

    await act(c);

    expect(c.actionError.value).toMatch(message);
  });

  it("reports a failed delete and rethrows it", async () => {
    vi.mocked(secretsApi.deleteSecret).mockRejectedValueOnce(new Error("x"));
    const c = makeController();
    await expect(c.deleteSecret("DATABASE_URL")).rejects.toThrow("x");
    expect(c.actionError.value).toBe("Could not delete the secret.");
  });

  it("downloads a value without a file tag under its key", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "API_KEY",
      value: "k",
      version: 1,
    });
    const c = makeController();
    await c.downloadFile("API_KEY");
    expect(saveBlob).toHaveBeenCalledWith(expect.any(Blob), "API_KEY");
  });

  it("saves nothing for a revealed value that isn't a file", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce({
      key: "API_KEY",
      value: "k",
      version: 1,
    });
    const c = makeController();
    await c.reveal("API_KEY");

    c.downloadRevealed();

    expect(saveBlob).not.toHaveBeenCalled();
  });

  it("asks nothing when references are turned on with nothing revealed", async () => {
    const c = makeController();
    await c.setShowReferences(true);
    expect(secretsApi.revealSecret).not.toHaveBeenCalled();
    expect(c.showReferences.value).toBe(false);
  });

  it("says so when references can't be filled in", async () => {
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce({ key: "URL", value: "${HOST}", version: 1 })
      .mockRejectedValueOnce(new Error("x"));
    const c = makeController();
    await c.reveal("URL");
    await c.setShowReferences(true);
    expect(c.actionError.value).toBe("Could not fill in the references.");
    expect(c.showReferences.value).toBe(false);
  });

  it("turns filled-in references off again", async () => {
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce({ key: "URL", value: "${HOST}", version: 1 })
      .mockResolvedValueOnce({ key: "URL", value: "db.local", version: 1 });
    const c = makeController();
    await c.reveal("URL");
    await c.setShowReferences(true);
    expect(c.showReferences.value).toBe(true);

    await c.setShowReferences(false);

    expect(c.showReferences.value).toBe(false);
  });

  it("exports with references filled in or as stored", async () => {
    vi.mocked(secretsApi.exportSecrets).mockResolvedValue(exported);
    const c = makeController();
    expect(await c.exportSecretsFile()).toBe(
      "DATABASE_URL=postgres://secret\nAPI_KEY=k-123\n",
    );
    expect(secretsApi.exportSecrets).toHaveBeenLastCalledWith("env_1", {});
    await c.exportSecretsFile(undefined, { resolve: true });
    expect(secretsApi.exportSecrets).toHaveBeenLastCalledWith("env_1", {
      references: "resolve",
    });
  });

  /** Opens the editor with a changed draft whose preview fails with `cause`. */
  async function draftThatFails(cause: unknown) {
    mockEditorLoad();
    const c = makeController();
    await c.openEditor();
    c.editorContent.value = "DATABASE_URL=x\n";
    vi.mocked(secretsApi.importSecrets).mockRejectedValueOnce(cause);
    return c;
  }

  it.each([
    [
      "a stale preview",
      new ApiError(409, { IMPORT_PREVIEW_STALE: "stale" }),
      /^The secrets changed\. Preview your changes again\.$/,
    ],
    [
      "a key that became a file",
      new ApiError(409, { SECRET_IS_FILE: "file" }),
      /now holds a file/,
    ],
    [
      "a bad draft",
      new Error("x"),
      /^The changes are not valid\. Check the editor and try again\.$/,
    ],
  ])("explains %s", async (_case, cause, message) => {
    const c = await draftThatFails(cause);

    expect(await c.saveDraft()).toBe(false);

    expect(c.editorError.value).toMatch(message);
  });

  it("says nothing when a preview is aborted", async () => {
    const c = await draftThatFails(new DOMException("stop", "AbortError"));

    expect(await c.saveDraft()).toBe(false);

    expect(c.editorError.value).toBeNull();
  });

  it("refetches the list when a key became a file", async () => {
    vi.mocked(secretsApi.listSecrets).mockResolvedValue([metadata]);
    mockEditorLoad();
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toEqual([metadata]));
    await c.openEditor();
    c.editorContent.value = "DATABASE_URL=x\n";
    vi.mocked(secretsApi.importSecrets).mockRejectedValueOnce(
      new ApiError(409, { SECRET_IS_FILE: "file" }),
    );

    await c.saveDraft();

    await vi.waitFor(() =>
      expect(secretsApi.listSecrets).toHaveBeenCalledTimes(2),
    );
  });

  it("drops an editor load for an environment left meanwhile", async () => {
    let finish!: (value: { layout: string }) => void;
    vi.mocked(secretsApi.getEnvLayout).mockReturnValueOnce(
      new Promise((resolve) => (finish = resolve)),
    );
    const environmentId = ref("env_1");
    const c = mountController(() =>
      useSecretsPanelController(environmentId),
    ).controller;
    const pending = c.openEditor();
    environmentId.value = "env_2";
    await nextTick();
    finish({ layout: storedLayout });
    await pending;
    expect(secretsApi.exportSecrets).not.toHaveBeenCalled();
    expect(c.editorContent.value).toBeNull();
  });
});

describe("useSecretsPanelController — environment left mid-request", () => {
  /** A promise the test settles by hand. */
  function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (cause: unknown) => void;
    const promise = new Promise<T>((done, fail) => {
      resolve = done;
      reject = fail;
    });
    return { promise, resolve, reject };
  }

  function mountWithEnvironment() {
    const environmentId = ref("env_1");
    const c = mountController(() =>
      useSecretsPanelController(environmentId),
    ).controller;
    return {
      c,
      leave: async () => {
        environmentId.value = "env_2";
        await nextTick();
      },
    };
  }

  const revealed = { key: "API_KEY", value: "k", version: 1 };

  it("is loading only until the first rows arrive", async () => {
    const first = deferred<(typeof metadata)[]>();
    vi.mocked(secretsApi.listSecrets).mockReturnValueOnce(first.promise);
    const c = makeController();
    expect(c.loading.value).toBe(true);
    first.resolve([metadata]);
    await vi.waitFor(() => expect(c.loading.value).toBe(false));
  });

  it("lists every row while the filter is empty", async () => {
    vi.mocked(secretsApi.listSecrets).mockResolvedValueOnce([metadata]);
    const c = makeController();
    await vi.waitFor(() => expect(c.visibleSecrets.value).toEqual([metadata]));
  });

  it("clears the rows when a refresh fails", async () => {
    vi.mocked(secretsApi.listSecrets)
      .mockResolvedValueOnce([metadata])
      .mockRejectedValueOnce(new Error("down"));
    const c = makeController();
    await vi.waitFor(() => expect(c.secrets.value).toEqual([metadata]));

    await c.reload();

    await vi.waitFor(() =>
      expect(c.loadError.value).toBe("Could not load secrets."),
    );
    expect(c.secrets.value).toBeNull();
  });

  it.each(["reveal", "copyValue", "downloadFile"] as const)(
    "drops a %s answer for an environment left meanwhile",
    async (action) => {
      const writeText = vi.fn(async () => undefined);
      Object.defineProperty(navigator, "clipboard", {
        value: { writeText },
        configurable: true,
      });
      const answer = deferred<secretsApi.RevealedSecret>();
      vi.mocked(secretsApi.revealSecret).mockReturnValueOnce(answer.promise);
      const { c, leave } = mountWithEnvironment();
      const pending = c[action]("API_KEY");
      await leave();
      answer.resolve(revealed);
      await pending;
      expect(c.revealedKey.value).toBeNull();
      expect(c.copiedKey.value).toBeNull();
      expect(writeText).not.toHaveBeenCalled();
      expect(saveBlob).not.toHaveBeenCalled();
    },
  );

  it.each(["reveal", "copyValue", "downloadFile"] as const)(
    "says nothing when %s fails after the environment changed",
    async (action) => {
      const answer = deferred<secretsApi.RevealedSecret>();
      vi.mocked(secretsApi.revealSecret).mockReturnValueOnce(answer.promise);
      const { c, leave } = mountWithEnvironment();
      const pending = c[action]("API_KEY");
      await leave();
      answer.reject(new Error("x"));
      await pending;
      expect(c.actionError.value).toBeNull();
    },
  );

  it("says nothing when filling in references fails after the environment changed", async () => {
    const answer = deferred<secretsApi.RevealedSecret>();
    vi.mocked(secretsApi.revealSecret)
      .mockResolvedValueOnce(revealed)
      .mockReturnValueOnce(answer.promise);
    const { c, leave } = mountWithEnvironment();
    await c.reveal("API_KEY");
    const pending = c.setShowReferences(true);
    await leave();
    answer.reject(new Error("x"));
    await pending;
    expect(c.actionError.value).toBeNull();
  });

  it("restarts the Copied note when a second copy lands", async () => {
    vi.useFakeTimers();
    try {
      Object.defineProperty(navigator, "clipboard", {
        value: { writeText: vi.fn(async () => undefined) },
        configurable: true,
      });
      vi.mocked(secretsApi.revealSecret).mockResolvedValue(revealed);
      const c = makeController();
      await c.copyValue("API_KEY");
      await vi.advanceTimersByTimeAsync(1500);
      await c.copyValue("DATABASE_URL");

      await vi.advanceTimersByTimeAsync(1000);
      expect(c.copiedKey.value).toBe("DATABASE_URL");
      await vi.advanceTimersByTimeAsync(1000);
      expect(c.copiedKey.value).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("keeps a revealed value when another key is deleted", async () => {
    vi.mocked(secretsApi.revealSecret).mockResolvedValueOnce(revealed);
    vi.mocked(secretsApi.deleteSecret).mockResolvedValueOnce();
    const c = makeController();
    await c.reveal("API_KEY");
    await c.deleteSecret("DATABASE_URL");
    expect(c.revealedKey.value).toBe("API_KEY");
  });

  it("reads no values once the editor is closed before the layout arrives", async () => {
    const layout = deferred<{ layout: string }>();
    vi.mocked(secretsApi.getEnvLayout).mockReturnValueOnce(layout.promise);
    const c = makeController();
    const opening = c.openEditor();
    c.closeEditor();
    layout.resolve({ layout: storedLayout });
    await opening;
    expect(secretsApi.exportSecrets).not.toHaveBeenCalled();
    expect(c.editorAwaitingReauth.value).toBe(false);
  });

  it("drops editor values that arrive after the environment changed", async () => {
    const values = deferred<typeof exported>();
    vi.mocked(secretsApi.getEnvLayout).mockResolvedValueOnce({
      layout: storedLayout,
    });
    vi.mocked(secretsApi.exportSecrets).mockReturnValueOnce(values.promise);
    const { c, leave } = mountWithEnvironment();
    const opening = c.openEditor();
    await vi.waitFor(() =>
      expect(secretsApi.exportSecrets).toHaveBeenCalledTimes(1),
    );
    await leave();
    values.resolve(exported);
    await opening;
    expect(c.editorContent.value).toBeNull();
  });

  it("drops a parked editor load once the editor closes", async () => {
    vi.mocked(secretsApi.getEnvLayout).mockResolvedValueOnce({
      layout: storedLayout,
    });
    vi.mocked(secretsApi.exportSecrets).mockRejectedValueOnce(
      new ApiError(403, { RECENT_AUTHENTICATION_REQUIRED: "confirm" }),
    );
    const c = makeController();
    const opening = c.openEditor();
    await vi.waitFor(() => expect(c.editorAwaitingReauth.value).toBe(true));
    c.closeEditor();
    await opening;
    expect(c.editorLoadError.value).toBeNull();
  });

  it("drops a preview that arrives after the environment changed", async () => {
    mockEditorLoad();
    const preview = deferred<secretsApi.ImportSecretsResponse>();
    const { c, leave } = mountWithEnvironment();
    await c.openEditor();
    c.editorContent.value = "DATABASE_URL=changed\n";
    vi.mocked(secretsApi.importSecrets).mockReturnValueOnce(preview.promise);
    const saving = c.saveDraft();
    await leave();
    preview.resolve({
      addedKeys: [],
      updatedKeys: ["DATABASE_URL"],
      unchangedKeys: [],
      deletedKeys: [],
      dryRun: true,
      revision: "rev-1",
    });
    expect(await saving).toBe(false);
    expect(c.editorDiff.value).toBeNull();
  });
});
