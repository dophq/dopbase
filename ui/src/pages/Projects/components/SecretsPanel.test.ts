import { createApp, h, nextTick, ref } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Level } from "~/services/access.api";
import type { FilledInValue } from "~/services/secrets.api";
import { useAuthStore } from "~/stores/auth.store";

const { controller } = await vi.hoisted(async () => {
  const { computed, ref } = await import("vue");
  const secrets = ref<{ key: string }[]>([]);
  const filter = ref("");
  const none = <T>() => ref<T | null>(null);
  return {
    controller: {
      secrets,
      filter,
      visibleSecrets: computed(() =>
        secrets.value.filter((secret) => secret.key.includes(filter.value)),
      ),
      copiedKey: none<string>(),
      copyValue: vi.fn(),
      downloadFile: vi.fn(),
      downloadRevealed: vi.fn(),
      loading: ref(false),
      loadError: ref(null),
      actionError: ref<string | null>(null),
      revealedKey: none<string>(),
      revealingKey: none<string>(),
      revealedValue: none<string>(),
      revealedFile: none<{ name: string; encoding: string; size: number }>(),
      revealCountdown: ref("28s"),
      showReferences: ref(false),
      revealedResolved: none<FilledInValue>(),
      resolvingReferences: ref(false),
      setShowReferences: vi.fn(),
      editorHiddenFiles: ref<string[]>([]),
      editorContent: ref(""),
      editorLoading: ref(false),
      editorLoadError: ref(null),
      editorAwaitingReauth: ref(false),
      editorSaving: ref(false),
      editorError: ref(null),
      editorDiff: ref(null),
      editorIssues: ref([]),
      editorDirty: ref(false),
      editorCanSave: ref(false),
      hideRevealed: vi.fn(),
      reveal: vi.fn(),
      openEditor: vi.fn(),
      closeEditor: vi.fn(),
      saveDraft: vi.fn(),
      applyDraft: vi.fn(),
      discardDraft: vi.fn(),
      backToEditing: vi.fn(),
      reload: vi.fn(),
      setSecret: vi.fn(async () => undefined),
      generateSecret: vi.fn(async () => undefined),
      deleteSecret: vi.fn(async () => undefined),
      exportSecretsFile: vi.fn(async () => undefined),
    },
  };
});

vi.mock("./SecretsPanel.controller", () => ({
  useSecretsPanelController: () => controller,
}));
const dropImport = await vi.hoisted(async () => {
  const { ref } = await import("vue");
  return {
    parsing: ref(false),
    fileError: ref<string | null>(null),
    parseErrors: ref<string[]>([]),
    processFile: vi.fn(),
  };
});
vi.mock("./ImportSecretsDialog.controller", () => ({
  useImportSecretsDialogController: () => dropImport,
}));
const routerPush = vi.hoisted(() => vi.fn());
const routeState = await vi.hoisted(async () => {
  const { reactive } = await import("vue");
  return reactive({
    name: "environment",
    query: {} as Record<string, string>,
    params: {},
  });
});
vi.mock("vue-router", () => ({
  useRoute: () => routeState,
  useRouter: () => ({ push: routerPush }),
}));
/** Each mocked child's `emit`, so a test can play its events. */
type Emit = (event: string, ...args: unknown[]) => void;
const emitters = vi.hoisted(
  () =>
    ({}) as {
      copy?: Emit;
      history?: Emit;
      importDialog?: Emit;
      exportDialog?: Emit;
      editor?: Emit;
      generator?: Emit;
    },
);
const empty = await vi.hoisted(async () => {
  const { ref } = await import("vue");
  return {
    view: ref<"loading" | "first-run" | "start">("first-run"),
    sources: ref<unknown[] | null>([]),
  };
});
vi.mock("./EmptyEnvironment.controller", () => ({
  useEmptyEnvironmentController: () => empty,
}));
const copyDialog = vi.hoisted(() => ({
  open: false,
  source: null as { name: string } | null,
  withValues: false,
}));
vi.mock("./CopySecretsDialog.vue", async () => {
  const { defineComponent: define } = await import("vue");
  return {
    default: define({
      props: {
        open: Boolean,
        source: { type: Object, default: null },
        withValues: Boolean,
      },
      setup(props, { emit }) {
        emitters.copy = emit as Emit;
        return () => {
          copyDialog.open = props.open;
          copyDialog.source = props.source as { name: string } | null;
          copyDialog.withValues = props.withValues;
          return null;
        };
      },
    }),
  };
});
const envEditor = vi.hoisted(() => ({
  insertionLine: vi.fn<() => number | null>(() => 8),
  insertText: vi.fn<(text: string) => Promise<void>>(async () => undefined),
  focus: vi.fn(),
}));
vi.mock("./EnvFileEditor.vue", async () => {
  const { defineComponent: define } = await import("vue");
  return {
    default: define({
      setup(_props, { emit, expose, slots }) {
        emitters.editor = emit as Emit;
        expose(envEditor);
        return () => slots.default?.();
      },
    }),
  };
});
const generator = vi.hoisted(() => ({
  open: false,
  line: null as number | null,
}));
vi.mock("./GeneratorSheet.vue", async () => {
  const { defineComponent: define } = await import("vue");
  return {
    default: define({
      props: { open: Boolean, line: { type: Number, default: null } },
      setup(props, { emit }) {
        emitters.generator = emit as Emit;
        return () => {
          generator.open = props.open;
          generator.line = props.line;
          return null;
        };
      },
    }),
  };
});
const toolbarDialogs = vi.hoisted(() => ({
  importOpen: false,
  exportOpen: false,
}));
vi.mock("./ImportSecretsDialog.vue", async () => {
  const { defineComponent: define } = await import("vue");
  return {
    default: define({
      props: { open: Boolean },
      setup(props, { emit }) {
        emitters.importDialog = emit as Emit;
        return () => {
          toolbarDialogs.importOpen = props.open;
          return null;
        };
      },
    }),
  };
});
vi.mock("./ExportSecretsDialog.vue", async () => {
  const { defineComponent: define } = await import("vue");
  return {
    default: define({
      props: { open: Boolean },
      setup(props, { emit }) {
        emitters.exportDialog = emit as Emit;
        return () => {
          toolbarDialogs.exportOpen = props.open;
          return null;
        };
      },
    }),
  };
});
const history = vi.hoisted(() => ({ key: null as string | null }));
vi.mock("./SecretHistoryDialog.vue", async () => {
  const { defineComponent: define } = await import("vue");
  return {
    default: define({
      props: { secretKey: { type: String, default: null } },
      setup(props, { emit }) {
        emitters.history = emit as Emit;
        return () => {
          history.key = props.secretKey;
          return null;
        };
      },
    }),
  };
});

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(value: string) => Promise<boolean>>(async () => true),
}));
vi.mock("~/utils/clipboard", () => clipboard);

import SecretsPanel from "./SecretsPanel.vue";

let app: ReturnType<typeof createApp> | null = null;
/** The environment the panel shows; a test changes it to switch. */
const environmentId = ref("env_1");

function render(level?: Level, canOpenAccess = false) {
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({
    render: () =>
      h(SecretsPanel, {
        environmentId: environmentId.value,
        environmentName: "production",
        environmentNames: ["dev", "production"],
        projectName: "payments",
        level,
        canOpenAccess,
      }),
  });
  app.mount(host);
  return host;
}

// Most tests use the Editor view, which the server turns on with
// DOPBASE_SECRET_EDITOR. The tests for the flag turn it off.
beforeEach(() => {
  useAuthStore().session = { features: ["secret_editor"] } as never;
});

function button(text: string): HTMLButtonElement | undefined {
  return Array.from(document.querySelectorAll("button")).find(
    (candidate) => candidate.textContent?.trim() === text,
  );
}

const API_KEY = {
  key: "API_KEY",
  version: 3,
  createdAt: "2026-10-01T00:00:00Z",
  updatedAt: "2026-10-23T00:00:00Z",
};
const TLS_CERT = {
  ...API_KEY,
  key: "TLS_CERT",
  version: 2,
  file: { name: "server.pem", encoding: "text", size: 1740 },
};
const ANDROID_KEYSTORE = {
  ...API_KEY,
  key: "ANDROID_KEYSTORE",
  version: 1,
  file: { name: "release.jks", encoding: "base64", size: 2355 },
};

function row(key: string): HTMLElement {
  return document.querySelector<HTMLElement>(
    `[data-testid="secret-row"][data-key="${key}"]`,
  )!;
}

async function openRowMenu(key: string): Promise<HTMLElement> {
  document
    .querySelector<HTMLButtonElement>(
      `button[aria-label="Actions for ${key}"]`,
    )!
    .click();
  await nextTick();
  return document.querySelector<HTMLElement>('[role="menu"]')!;
}

function inputValue(
  element: HTMLInputElement | HTMLTextAreaElement,
  value: string,
) {
  element.value = value;
  element.dispatchEvent(new Event("input", { bubbles: true }));
}

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = "";
  environmentId.value = "env_1";
  controller.setSecret.mockClear();
  controller.copyValue.mockClear();
  controller.downloadFile.mockClear();
  controller.reveal.mockClear();
  controller.hideRevealed.mockClear();
  controller.secrets.value = [];
  controller.filter.value = "";
  controller.actionError.value = null;
  clipboard.copyText.mockClear();
  clipboard.copyText.mockResolvedValue(true);
  controller.copiedKey.value = null;
  controller.revealedKey.value = null;
  controller.revealedValue.value = null;
  controller.revealedFile.value = null;
  controller.showReferences.value = false;
  controller.revealedResolved.value = null;
  controller.setShowReferences.mockClear();
  controller.editorHiddenFiles.value = [];
  controller.editorSaving.value = false;
  envEditor.insertText.mockClear();
  envEditor.focus.mockClear();
  dropImport.fileError.value = null;
  empty.view.value = "first-run";
  empty.sources.value = [];
  routerPush.mockClear();
});

describe("SecretsPanel history", () => {
  it("opens the history of a row from its menu", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();
    expect(history.key).toBeNull();

    const menu = await openRowMenu("API_KEY");
    Array.from(menu.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'))
      .find((item) => item.textContent?.trim() === "History")!
      .click();
    await nextTick();

    expect(history.key).toBe("API_KEY");
  });
});

describe("SecretsPanel table", () => {
  async function withFileRows(): Promise<void> {
    controller.secrets.value = [API_KEY, TLS_CERT, ANDROID_KEYSTORE] as never;
    render();
    await nextTick();
  }

  /** Shows TLS_CERT's content as the controller holds it once revealed. */
  async function revealCertificate(): Promise<void> {
    await withFileRows();
    controller.revealedKey.value = "TLS_CERT";
    controller.revealedValue.value = "line 1\nline 2\n";
    controller.revealedFile.value = TLS_CERT.file;
    await nextTick();
  }

  it("downloads a revealed file from its row", async () => {
    await revealCertificate();

    row("TLS_CERT")
      .querySelector<HTMLButtonElement>(
        '[data-testid="secret-revealed-download"]',
      )!
      .click();

    expect(controller.downloadRevealed).toHaveBeenCalledTimes(1);
  });

  it("leaves Add secret and Import out for a reader", async () => {
    controller.secrets.value = [API_KEY] as never;
    render("read");
    await nextTick();

    expect(button("Add secret")).toBeUndefined();
    expect(button("Import")).toBeUndefined();
  });
});

describe("SecretsPanel Editor view", () => {
  /** Opens the Editor view with these file secrets left out of it. */
  async function editorWithout(hidden: string[]): Promise<HTMLElement> {
    controller.secrets.value = [API_KEY, TLS_CERT, ANDROID_KEYSTORE] as never;
    controller.editorHiddenFiles.value = hidden;
    render();
    await nextTick();
    button("Editor")!.click();
    await nextTick();
    return document.querySelector<HTMLElement>(
      '[data-testid="env-editor-hidden-files"]',
    )!;
  }

  it.each([
    [
      ["TLS_CERT"],
      "TLS_CERT is left out and stays as it is when you save. Change it in Table.",
    ],
    [
      ["ANDROID_KEYSTORE", "TLS_CERT"],
      "ANDROID_KEYSTORE and TLS_CERT are left out and stay as they are when you save. Change them in Table.",
    ],
    [
      ["A", "B", "C", "D", "E"],
      "A, B, C and 2 more are left out and stay as they are when you save. Change them in Table.",
    ],
  ])("names the file secrets it leaves out: %j", async (hidden, note) => {
    const alert = await editorWithout(hidden);

    expect(alert.textContent?.replace(/\s+/g, " ")).toContain(note);
  });

  it("leads back to the table from the file secrets it leaves out", async () => {
    const alert = await editorWithout(["TLS_CERT"]);

    alert.querySelector("button")!.click();
    await nextTick();

    expect(
      document.querySelector('[data-testid="secrets-table"]'),
    ).not.toBeNull();
  });

  it("goes back to the table when the environment changes", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();

    button("Editor")?.click();
    await nextTick();
    expect(
      document.querySelector('[data-testid="env-editor-save"]'),
    ).not.toBeNull();

    environmentId.value = "env_2";
    await nextTick();
    expect(
      document.querySelector('[data-testid="env-editor-save"]'),
    ).toBeNull();
    expect(
      document.querySelector('[data-testid="secrets-table"]'),
    ).not.toBeNull();
  });
});

describe("SecretsPanel generator", () => {
  const generate = () =>
    document.querySelector<HTMLButtonElement>(
      '[data-testid="env-editor-generate"]',
    );

  async function openEditorView(): Promise<void> {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();
    button("Editor")!.click();
    await nextTick();
  }

  async function openGenerator(): Promise<void> {
    await openEditorView();
    generate()!.click();
    await nextTick();
  }

  it("is offered in the Editor view only", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();
    expect(generate()).toBeNull();

    button("Editor")!.click();
    await nextTick();

    expect(generate()!.disabled).toBe(false);
  });

  it("opens for the line the caret is on", async () => {
    await openGenerator();

    expect(generator).toEqual({ open: true, line: 8 });
  });

  it("puts the value in the editor and closes", async () => {
    await openGenerator();

    emitters.generator!("insert", "made-in-the-browser");
    await nextTick();

    expect(envEditor.insertText).toHaveBeenCalledExactlyOnceWith(
      "made-in-the-browser",
    );
    expect(generator.open).toBe(false);
  });

  it("closes without touching the editor", async () => {
    await openGenerator();

    emitters.generator!("close");
    await nextTick();

    expect(generator.open).toBe(false);
    expect(envEditor.insertText).not.toHaveBeenCalled();
  });

  it("closes when the environment changes", async () => {
    await openGenerator();

    environmentId.value = "env_2";
    await nextTick();

    expect(generator.open).toBe(false);
  });

  it.each([
    ["saving", () => (controller.editorSaving.value = true)],
    ["loading", () => (controller.editorContent.value = null as never)],
  ])("is off while the draft is %s", async (_, change) => {
    await openEditorView();

    change();
    await nextTick();

    expect(generate()!.disabled).toBe(true);
  });
});

describe("SecretsPanel empty environment", () => {
  it("says so when a dropped file isn't a .env file", async () => {
    render();
    await nextTick();
    expect(
      document.querySelector('[data-testid="drop-file-error"]'),
    ).toBeNull();

    dropImport.fileError.value =
      "release.jks isn't a .env file. To store it as a secret, use Add secret.";
    await nextTick();

    expect(
      document.querySelector('[data-testid="drop-file-error"]')?.textContent,
    ).toContain("release.jks isn't a .env file.");
  });

  it("walks a writer through the first secrets instead of the toolbar", async () => {
    render();
    await nextTick();

    expect(document.querySelector('[data-testid="first-run"]')).not.toBeNull();
    expect(
      document.querySelector('[data-testid="secrets-toolbar"]'),
    ).toBeNull();
  });

  it("names this project and environment in the first-run commands", async () => {
    render();
    await nextTick();

    expect(
      document.querySelector('[data-testid="first-run"]')?.textContent,
    ).toContain("dopbase import payments/production .env");
  });

  it("waits for the project's environments before picking a start", async () => {
    empty.view.value = "loading";
    render();
    await nextTick();

    expect(
      document.querySelector('[data-testid="empty-skeleton"]'),
    ).not.toBeNull();
    expect(document.querySelector('[data-testid="first-run"]')).toBeNull();
  });

  it("starts from another environment's keys, values left empty by default", async () => {
    empty.view.value = "start";
    empty.sources.value = [
      { id: "env_dev", name: "dev", secretCount: 14, canCopyValues: true },
      { id: "env_qa", name: "qa", secretCount: 2, canCopyValues: true },
    ];
    render();
    await nextTick();

    button("Review 14 keys")!.click();
    await nextTick();

    expect(copyDialog).toMatchObject({
      open: true,
      source: { name: "dev" },
      withValues: false,
    });
  });

  it("asks for values only when chosen and readable", async () => {
    empty.view.value = "start";
    empty.sources.value = [
      { id: "env_dev", name: "dev", secretCount: 14, canCopyValues: true },
    ];
    render();
    await nextTick();

    button("Keys and values")?.click();
    await nextTick();
    button("Review 14 keys")?.click();
    await nextTick();

    expect(copyDialog.withValues).toBe(true);
  });

  it("tells a reader they can read the values here", async () => {
    render("read", true);
    await nextTick();

    expect(
      document.querySelector('[data-testid="secrets-read-only-empty"]')
        ?.textContent,
    ).toContain("You can read");
  });

  it("sends a reader to the Access tab to ask for write access", async () => {
    render("read", true);
    await nextTick();

    button("See who has access")!.click();

    expect(routerPush).toHaveBeenCalledWith({
      name: "project-access",
      params: { projectRef: "payments" },
    });
  });

  it("offers no Access link to a reader who can't open the Access tab", async () => {
    render("read");
    await nextTick();

    const state = document.querySelector(
      '[data-testid="secrets-read-only-empty"]',
    );
    expect(state?.textContent).toContain(
      "A project manager of payments can add them",
    );
    expect(button("See who has access")).toBeUndefined();
  });
});

describe("SecretsPanel copy feedback", () => {
  function withKeys(names: string[]): void {
    controller.secrets.value = names.map((key) => ({
      ...API_KEY,
      key,
    })) as never;
  }
  it("clears the blocked-copy note once a copy works", async () => {
    withKeys(["DATABASE_URL"]);
    render();
    await nextTick();
    clipboard.copyText.mockResolvedValueOnce(false);
    const copy = () =>
      row("DATABASE_URL")
        .querySelector<HTMLButtonElement>('[data-testid="secret-copy-key"]')!
        .click();

    copy();
    await vi.waitFor(() =>
      expect(document.body.textContent).toContain(
        "The browser blocked the copy",
      ),
    );
    copy();
    await vi.waitFor(() =>
      expect(document.body.textContent).not.toContain(
        "The browser blocked the copy",
      ),
    );
  });

  it("keeps another error when a copy works", async () => {
    withKeys(["DATABASE_URL"]);
    controller.actionError.value = "Could not reveal the secret.";
    render();
    await nextTick();
    row("DATABASE_URL")
      .querySelector<HTMLButtonElement>('[data-testid="secret-copy-key"]')!
      .click();
    await vi.waitFor(() => expect(clipboard.copyText).toHaveBeenCalled());
    await nextTick();

    expect(document.body.textContent).toContain("Could not reveal the secret.");
  });
});

describe("SecretsPanel everyday actions", () => {
  afterEach(() => {
    controller.loading.value = false;
    controller.loadError.value = null as never;
    controller.editorDirty.value = false;
    controller.editorLoadError.value = null as never;
    controller.editorAwaitingReauth.value = false;
    controller.editorDiff.value = null as never;
    controller.editorContent.value = "";
    controller.deleteSecret.mockReset();
    controller.deleteSecret.mockResolvedValue(undefined);
    toolbarDialogs.importOpen = false;
    toolbarDialogs.exportOpen = false;
    vi.clearAllMocks();
  });

  async function withRow(): Promise<void> {
    controller.secrets.value = [API_KEY, TLS_CERT] as never;
    render();
    await nextTick();
  }

  const menuItem = (menu: HTMLElement, label: string) =>
    Array.from(
      menu.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
    ).find((item) => item.textContent?.trim() === label);

  it("binds the filter field", async () => {
    await withRow();
    inputValue(
      document.querySelector<HTMLInputElement>(
        'input[placeholder="Filter keys"]',
      )!,
      "TLS",
    );
    expect(controller.filter.value).toBe("TLS");
  });

  it("names the typed filter when no key matches it", async () => {
    await withRow();
    inputValue(
      document.querySelector<HTMLInputElement>(
        'input[placeholder="Filter keys"]',
      )!,
      "NOPE",
    );
    await nextTick();

    expect(
      document.querySelector('[data-testid="secrets-no-match"]')?.textContent,
    ).toContain("“NOPE”");
  });

  const toolbarDialogCases = [
    ["Export", "secrets-export", "exportOpen", "exportDialog"],
    ["Import", "secrets-import", "importOpen", "importDialog"],
  ] as const;

  it.each(toolbarDialogCases)(
    "opens %s from the toolbar",
    async (_name, testId, open) => {
      await withRow();

      document
        .querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`)!
        .click();
      await nextTick();

      expect(toolbarDialogs[open]).toBe(true);
    },
  );

  it.each(toolbarDialogCases)(
    "closes %s when it asks to",
    async (_name, testId, open, emitter) => {
      await withRow();
      document
        .querySelector<HTMLButtonElement>(`[data-testid="${testId}"]`)!
        .click();
      await nextTick();

      emitters[emitter]!("close");
      await nextTick();

      expect(toolbarDialogs[open]).toBe(false);
    },
  );

  it("shows a skeleton on the first load", async () => {
    controller.loading.value = true;
    render();
    await nextTick();

    expect(
      document.querySelector('[data-testid="secrets-skeleton"]'),
    ).not.toBeNull();
  });

  it("shows the load error instead of the table", async () => {
    controller.secrets.value = [API_KEY] as never;
    controller.loadError.value = "Could not load secrets." as never;
    render();
    await nextTick();

    expect(document.body.textContent).toContain("Could not load secrets.");
    expect(document.querySelector('[data-testid="secrets-table"]')).toBeNull();
  });

  it("reveals from the row menu", async () => {
    await withRow();

    menuItem(await openRowMenu("API_KEY"), "Reveal")!.click();

    expect(controller.reveal).toHaveBeenCalledWith("API_KEY");
  });

  it("hides a revealed value from the row menu", async () => {
    await withRow();
    controller.revealedKey.value = "API_KEY";
    controller.revealedValue.value = "sk_live_1";
    await nextTick();

    menuItem(await openRowMenu("API_KEY"), "Hide")!.click();

    expect(controller.hideRevealed).toHaveBeenCalledTimes(1);
  });

  it("downloads a file secret from its menu", async () => {
    await withRow();
    const menu = await openRowMenu("TLS_CERT");
    menuItem(menu, "Download file")!.click();
    expect(controller.downloadFile).toHaveBeenCalledWith("TLS_CERT");
  });

  const deleteDialog = () =>
    document.querySelector<HTMLElement>(
      '[role="dialog"][aria-label="Delete secret"]',
    );

  /** Opens Delete for API_KEY and types its key to confirm. */
  async function confirmDeleteOfApiKey(): Promise<void> {
    await withRow();
    menuItem(await openRowMenu("API_KEY"), "Delete")!.click();
    await nextTick();
    inputValue(
      deleteDialog()!.querySelector<HTMLInputElement>("input")!,
      "API_KEY",
    );
    await nextTick();
  }

  it("deletes a secret once its key is typed", async () => {
    await confirmDeleteOfApiKey();

    button("Delete secret")!.click();

    await vi.waitFor(() => expect(deleteDialog()).toBeNull());
    expect(controller.deleteSecret).toHaveBeenCalledWith("API_KEY");
  });

  it("says when a delete fails", async () => {
    await confirmDeleteOfApiKey();
    controller.deleteSecret.mockRejectedValueOnce(new Error("offline"));

    button("Delete secret")!.click();

    await vi.waitFor(() =>
      expect(deleteDialog()?.textContent).toContain(
        "The secret could not be deleted.",
      ),
    );
  });

  it("closes the Add secret form with Cancel", async () => {
    await withRow();
    button("Add secret")!.click();
    await nextTick();
    expect(
      document.querySelector('[role="dialog"][aria-label="Add secret"]'),
    ).not.toBeNull();

    button("Cancel")!.click();
    await nextTick();
    expect(
      document.querySelector('[role="dialog"][aria-label="Add secret"]'),
    ).toBeNull();
  });

  it("saves a new secret through the controller and closes the form", async () => {
    await withRow();
    button("Add secret")!.click();
    await nextTick();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "NEW_KEY",
    );
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "v1",
    );
    await nextTick();

    button("Save secret")!.click();

    await vi.waitFor(() =>
      expect(
        document.querySelector('[role="dialog"][aria-label="Add secret"]'),
      ).toBeNull(),
    );
    expect(controller.setSecret).toHaveBeenCalledWith("NEW_KEY", "v1");
  });

  it("hides a revealed value when its edit form opens", async () => {
    await withRow();
    controller.revealedKey.value = "API_KEY";
    controller.revealedValue.value = "sk_live_1";
    await nextTick();

    menuItem(await openRowMenu("API_KEY"), "Edit value")!.click();
    await nextTick();

    expect(controller.hideRevealed).toHaveBeenCalledTimes(1);
  });

  describe("Editor", () => {
    async function openEditorView(): Promise<void> {
      await withRow();
      button("Editor")!.click();
      await nextTick();
    }

    it("asks before throwing away unsaved edits when going back to Table", async () => {
      await openEditorView();
      controller.editorDirty.value = true;
      await nextTick();
      expect(document.body.textContent).toContain("unsaved changes");

      button("Table")!.click();
      await nextTick();
      expect(
        document.querySelector(
          '[role="dialog"][aria-label="Discard unsaved changes?"]',
        ),
      ).not.toBeNull();
      button("Discard changes")!.click();
      await nextTick();

      expect(controller.closeEditor).toHaveBeenCalled();
      expect(
        document.querySelector('[data-testid="secrets-table"]'),
      ).not.toBeNull();
    });

    it("offers Try again when the editor couldn't load", async () => {
      await openEditorView();
      controller.editorContent.value = null as never;
      controller.editorLoadError.value = "Could not load the secrets." as never;
      await nextTick();
      expect(document.body.textContent).toContain(
        "Could not load the secrets.",
      );

      controller.openEditor.mockClear();
      button("Try again")!.click();
      expect(controller.openEditor).toHaveBeenCalledTimes(1);
    });

    it("waits for the password before loading values", async () => {
      await openEditorView();
      controller.editorContent.value = null as never;
      controller.editorAwaitingReauth.value = true;
      await nextTick();
      expect(
        document.querySelector('[data-testid="env-editor-awaiting-reauth"]'),
      ).not.toBeNull();
    });

    async function withSummary(): Promise<HTMLElement> {
      await openEditorView();
      controller.editorDiff.value = {
        addedKeys: ["NEW_KEY"],
        updatedKeys: ["API_KEY", "DB_USER"],
        unchangedKeys: [],
        deletedKeys: ["OLD_KEY"],
      } as never;
      await nextTick();
      return document.querySelector<HTMLElement>(
        '[data-testid="env-editor-diff"]',
      )!;
    }

    it("counts what a save will change, leaving out empty groups", async () => {
      const diff = await withSummary();

      expect(diff.textContent).toContain("Added (1)");
      expect(diff.textContent).toContain("Updated (2)");
      expect(diff.textContent).toContain("Deleted (1)");
      expect(diff.textContent).not.toContain("Unchanged");
    });

    it("goes back to editing from the summary", async () => {
      await withSummary();

      button("Back to editing")!.click();

      expect(controller.backToEditing).toHaveBeenCalledTimes(1);
    });

    it("moves the focus to the summary when it opens", async () => {
      const diff = await withSummary();

      expect(document.activeElement).toBe(diff);
    });

    it("gives the text its focus back on Back to editing", async () => {
      await withSummary();

      button("Back to editing")!.click();
      await nextTick();

      expect(envEditor.focus).toHaveBeenCalledOnce();
    });

    it("leaves the focus alone when typing closes the summary", async () => {
      await withSummary();

      controller.editorDiff.value = null;
      await nextTick();

      expect(envEditor.focus).not.toHaveBeenCalled();
    });
  });
});

describe("SecretsPanel dialogs and events", () => {
  afterEach(() => {
    routeState.query = {};
    controller.editorError.value = null as never;
    controller.editorContent.value = "";
    controller.editorDirty.value = false;
    toolbarDialogs.importOpen = false;
    vi.restoreAllMocks();
    vi.clearAllMocks();
  });

  const menuItem = (menu: HTMLElement, label: string) =>
    Array.from(
      menu.querySelectorAll<HTMLButtonElement>('[role="menuitem"]'),
    ).find((item) => item.textContent?.trim() === label);

  async function withRows(): Promise<void> {
    controller.secrets.value = [API_KEY, TLS_CERT] as never;
    render();
    await nextTick();
  }

  it("reloads after coming back from the full-page import", async () => {
    await withRows();
    routeState.query = { imported: "1700000000" };
    await nextTick();
    expect(controller.reload).toHaveBeenCalled();
  });

  it("hides the revealed value after a rollback", async () => {
    await withRows();

    emitters.history!("rolled-back", { key: "API_KEY", version: 4 });

    expect(controller.hideRevealed).toHaveBeenCalledTimes(1);
  });

  it("reloads after a rollback", async () => {
    await withRows();

    emitters.history!("rolled-back", { key: "API_KEY", version: 4 });

    expect(controller.reload).toHaveBeenCalledTimes(1);
  });

  it("closes the history when it asks to", async () => {
    await withRows();
    menuItem(await openRowMenu("API_KEY"), "History")!.click();
    await nextTick();

    emitters.history!("close");
    await nextTick();

    expect(history.key).toBeNull();
  });

  it("opens the history from the edit form", async () => {
    await withRows();
    menuItem(await openRowMenu("API_KEY"), "Edit value")!.click();
    await nextTick();
    [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')]
      .find((element) => element.textContent?.includes("See history"))!
      .click();
    await nextTick();
    expect(history.key).toBe("API_KEY");
  });

  it("closes the edit form when it opens the history", async () => {
    await withRows();
    menuItem(await openRowMenu("API_KEY"), "Edit value")!.click();
    await nextTick();
    [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')]
      .find((element) => element.textContent?.includes("See history"))!
      .click();
    await nextTick();

    expect(
      document.querySelector('[role="dialog"][aria-label="Update secret"]'),
    ).toBeNull();
  });

  it("copies a text file's content from its menu", async () => {
    await withRows();
    menuItem(await openRowMenu("TLS_CERT"), "Copy value")!.click();
    expect(controller.copyValue).toHaveBeenCalledWith("TLS_CERT");
  });

  it("closes the delete dialog with Cancel", async () => {
    await withRows();
    menuItem(await openRowMenu("API_KEY"), "Delete")!.click();
    await nextTick();

    button("Cancel")!.click();
    await nextTick();

    expect(
      document.querySelector('[role="dialog"][aria-label="Delete secret"]'),
    ).toBeNull();
  });

  it("stays in the editor when the discard is cancelled", async () => {
    await withRows();
    button("Editor")!.click();
    await nextTick();
    controller.editorDirty.value = true;
    await nextTick();
    button("Table")!.click();
    await nextTick();

    button("Cancel")!.click();
    await nextTick();

    expect(
      document.querySelector(
        '[role="dialog"][aria-label="Discard unsaved changes?"]',
      ),
    ).toBeNull();
    expect(document.querySelector('[data-testid="secrets-table"]')).toBeNull();
  });

  it("passes the editor's text to the controller", async () => {
    await withRows();
    button("Editor")!.click();
    await nextTick();

    emitters.editor!("update:modelValue", "API_KEY=new");

    expect(controller.editorContent.value).toBe("API_KEY=new");
  });

  it("shows a save error under the editor", async () => {
    await withRows();
    button("Editor")!.click();
    await nextTick();

    controller.editorError.value = "Line 2 has no '='." as never;
    await nextTick();

    expect(document.body.textContent).toContain("Line 2 has no '='.");
  });

  /** An empty environment, with other environments to copy from or not. */
  async function emptyEnvironment(view: "first-run" | "start"): Promise<void> {
    empty.view.value = view;
    empty.sources.value =
      view === "start"
        ? [{ id: "env_dev", name: "dev", secretCount: 3, canCopyValues: true }]
        : [];
    render();
    await nextTick();
  }

  it.each(["first-run", "start"] as const)(
    "opens the editor from Paste .env in the %s view",
    async (view) => {
      await emptyEnvironment(view);

      button("Paste .env")!.click();
      await nextTick();

      expect(controller.openEditor).toHaveBeenCalledTimes(1);
    },
  );

  it.each(["first-run", "start"] as const)(
    "opens Import from Choose a file in the %s view",
    async (view) => {
      await emptyEnvironment(view);

      button("Choose a file")!.click();
      await nextTick();

      expect(toolbarDialogs.importOpen).toBe(true);
    },
  );

  it("reloads once secrets are copied in", async () => {
    await emptyEnvironment("start");

    emitters.copy!("copied", { copied: 3 });

    expect(controller.reload).toHaveBeenCalledTimes(1);
  });

  it("closes the copy dialog when it asks to", async () => {
    await emptyEnvironment("start");
    button("Review 3 keys")!.click();
    await nextTick();
    expect(copyDialog.open).toBe(true);

    emitters.copy!("close");
    await nextTick();

    expect(copyDialog.open).toBe(false);
  });
});

describe("SecretsPanel without the editor", () => {
  function editorOff(): void {
    useAuthStore().session = { features: [] } as never;
  }

  it("shows the table with no Table and Editor switch", async () => {
    editorOff();
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();

    expect(row("API_KEY")).not.toBeNull();
    expect(
      document.querySelector(
        '[role="radiogroup"][aria-label="Show secrets as"]',
      ),
    ).toBeNull();
  });

  it("leaves Paste .env out of an empty environment", async () => {
    editorOff();
    render();
    await nextTick();

    expect(button("Choose a file")).toBeDefined();
    expect(button("Paste .env")).toBeUndefined();
  });
});

describe("SecretsPanel with secret references", () => {
  const DB_USER = { ...API_KEY, key: "DB_USER", version: 1 };

  function referencesOn(): void {
    useAuthStore().session = { features: ["secret_references"] } as never;
  }

  it("suggests the text secrets in the Value field, not files or itself", async () => {
    referencesOn();
    controller.secrets.value = [API_KEY, DB_USER, TLS_CERT] as never;
    render();
    await nextTick();
    button("Add secret")?.click();
    await nextTick();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "DB_USER",
    );
    await nextTick();
    const field = document.querySelector<HTMLTextAreaElement>(
      'textarea[name="value"]',
    )!;
    expect(
      document.querySelector('[data-testid="secret-value-field"]'),
    ).not.toBeNull();
    field.focus();
    field.value = "${";
    field.setSelectionRange(2, 2);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await nextTick();
    const options = Array.from(
      document.querySelectorAll('[role="option"]'),
    ).map((option) => option.textContent?.trim());
    expect(options).toEqual(["API_KEY"]);
  });

  it("keeps the plain Value box while references are off", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();
    button("Add secret")?.click();
    await nextTick();
    expect(document.querySelector('textarea[name="value"]')).not.toBeNull();
    expect(
      document.querySelector('[data-testid="secret-value-field"]'),
    ).toBeNull();
  });

  it("colours references in a revealed value, but not one to itself", async () => {
    referencesOn();
    controller.secrets.value = [API_KEY, DB_USER] as never;
    render();
    await nextTick();
    controller.revealedKey.value = "API_KEY";
    controller.revealedValue.value = "user=${DB_USER} self=${API_KEY} ${HOME}";
    await nextTick();
    const value = row("API_KEY").querySelector(
      '[data-testid="secret-revealed-text"]',
    )!;
    expect(value.textContent).toBe("user=${DB_USER} self=${API_KEY} ${HOME}");
    expect(
      Array.from(value.querySelectorAll("[data-reference]")).map(
        (node) => node.textContent,
      ),
    ).toEqual(["${DB_USER}"]);
  });

  /** Reveals API_KEY with references on, stored with two of them. */
  async function revealWithReferences(): Promise<HTMLElement> {
    referencesOn();
    controller.secrets.value = [API_KEY, DB_USER] as never;
    render();
    await nextTick();
    controller.revealedKey.value = "API_KEY";
    controller.revealedValue.value = "u=${DB_USER} p=${DB_PASS}";
    await nextTick();
    return row("API_KEY");
  }

  it("asks to fill in references when the switch is turned on", async () => {
    const cell = await revealWithReferences();

    cell
      .querySelector<HTMLInputElement>(
        '[data-testid="secret-show-references"] input[role="switch"]',
      )!
      .click();

    expect(controller.setShowReferences).toHaveBeenCalledWith(true);
  });

  it("shows the filled-in value while the switch is on", async () => {
    controller.showReferences.value = true;
    controller.revealedResolved.value = {
      value: "u=app p=${DB_PASS}",
      unfilled: [{ reference: "${DB_PASS}", reason: "missing" }],
    };
    const cell = await revealWithReferences();

    expect(
      cell.querySelector('[data-testid="secret-revealed-text"]')?.textContent,
    ).toBe("u=app p=${DB_PASS}");
  });
});

describe("SecretsPanel save errors and edge cases", () => {
  afterEach(() => {
    routeState.name = "environment";
    routeState.query = {};
    controller.editorLoading.value = false;
    controller.reload.mockClear();
    vi.restoreAllMocks();
  });

  it("ignores a click on the view that is already open", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();

    button("Table")!.click();
    await nextTick();

    expect(controller.closeEditor).not.toHaveBeenCalled();
  });

  it("shows a skeleton while the editor loads", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();
    controller.editorLoading.value = true;

    button("Editor")!.click();
    await nextTick();

    expect(
      document.querySelector('[data-testid="env-editor-skeleton"]'),
    ).not.toBeNull();
  });

  it("tells someone with names only that they can see the keys", async () => {
    render("metadata");
    await nextTick();
    expect(
      document.querySelector('[data-testid="secrets-read-only-empty"]')
        ?.textContent,
    ).toContain("You can see the keys in");
  });

  it("doesn't reload for an import outside the environment page", async () => {
    controller.secrets.value = [API_KEY] as never;
    render();
    await nextTick();
    routeState.name = "project";
    routeState.query = { imported: "1700000000" };
    await nextTick();
    expect(controller.reload).not.toHaveBeenCalled();
  });
});
