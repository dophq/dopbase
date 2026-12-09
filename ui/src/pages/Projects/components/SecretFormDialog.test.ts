import { createApp, h, nextTick, reactive } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError } from "~/services/http.client";
import type { GenerateSpec, SecretFileInput, SecretMetadata } from "~/services";
import SecretFormDialog from "./SecretFormDialog.vue";

const save = vi.fn<
  (key: string, value: string, file?: SecretFileInput) => Promise<void>
>(async () => undefined);
const generate = vi.fn<(key: string, spec: GenerateSpec) => Promise<void>>(
  async () => undefined,
);
const closed = vi.fn();
const historyOpened = vi.fn<(key: string) => void>();

/** What the dialog opens for, as `SecretFormTarget` in the component. */
type Target = { mode: "create" } | { mode: "edit"; secret: SecretMetadata };

/** What the panel hands the dialog. A new target opens a fresh form. */
const state = reactive({
  target: null as Target | null,
  secrets: [] as SecretMetadata[],
  referenceKeys: null as string[] | null,
});

let app: ReturnType<typeof createApp> | null = null;

function mount(): void {
  if (app) return;
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({
    render: () =>
      h(SecretFormDialog, {
        target: state.target,
        secrets: state.secrets,
        referenceKeys: state.referenceKeys,
        environmentName: "production",
        save,
        generate,
        // The panel closes the dialog on each of these.
        onClose: () => {
          closed();
          state.target = null;
        },
        onSaved: () => {
          state.target = null;
        },
        onHistory: (key: string) => {
          historyOpened(key);
          state.target = null;
        },
      }),
  });
  app.mount(host);
}

/** Opens Add secret in an environment holding these secrets. */
async function openCreate(secrets: SecretMetadata[] = []): Promise<void> {
  state.secrets = secrets;
  state.target = { mode: "create" };
  mount();
  await nextTick();
}

/** Opens Update secret for this secret. */
async function openEdit(
  secret: SecretMetadata,
  secrets: SecretMetadata[] = [secret],
): Promise<void> {
  state.secrets = secrets;
  state.target = { mode: "edit", secret };
  mount();
  await nextTick();
}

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
} as SecretMetadata;
const TLS_CERT = {
  ...API_KEY,
  key: "TLS_CERT",
  version: 2,
  file: { name: "server.pem", encoding: "text", size: 1740 },
} as SecretMetadata;

/** Chooses Text or File in the Value area of the open form. */
async function chooseKind(kind: "text" | "file"): Promise<void> {
  document
    .querySelector<HTMLInputElement>(
      `input[name="secret-value-kind"][value="${kind}"]`,
    )!
    .click();
  await nextTick();
}

/** Chooses File, then picks files in the upload box's hidden file input. */
async function pickFiles(...files: File[]): Promise<void> {
  await chooseKind("file");
  const input = document.querySelector<HTMLInputElement>(
    '[data-testid="secret-file-input"]',
  )!;
  Object.defineProperty(input, "files", { value: files, configurable: true });
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await nextTick();
}

function inputValue(
  element: HTMLInputElement | HTMLTextAreaElement,
  value: string,
) {
  element.value = value;
  element.dispatchEvent(new Event("input", { bubbles: true }));
}

function useEmptyValueBox(): HTMLInputElement | undefined {
  return Array.from(
    document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]'),
  ).find(
    (box) => box.closest("label")?.textContent?.trim() === "Use empty value",
  );
}

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.innerHTML = "";
  state.target = null;
  state.secrets = [];
  state.referenceKeys = null;
  save.mockReset();
  save.mockResolvedValue(undefined);
  generate.mockReset();
  generate.mockResolvedValue(undefined);
  closed.mockClear();
  historyOpened.mockClear();
});

describe("SecretFormDialog create", () => {
  it("asks for a value before it saves a text secret", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "EMPTY_OK",
    );

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain(
      "Enter a value or select Use empty value.",
    );
  });

  it("asks for a file before it saves a file secret", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "EMPTY_OK",
    );
    await chooseKind("file");

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain("Choose a file to upload.");
  });

  it("disables the field for an empty value and restores an earlier draft", async () => {
    await openCreate();
    const value = document.querySelector<HTMLTextAreaElement>(
      'textarea[name="value"]',
    )!;
    const checkbox = useEmptyValueBox()!;
    inputValue(value, "draft-secret");

    checkbox.click();
    await nextTick();
    expect(value.disabled).toBe(true);
    expect(value.value).toBe("");

    checkbox.click();
    await nextTick();
    expect(value.disabled).toBe(false);
    expect(value.value).toBe("draft-secret");
  });

  it("saves an empty value once Use empty value is ticked", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "OPTIONAL_VALUE",
    );
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "draft-secret",
    );
    useEmptyValueBox()!.click();
    await nextTick();

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("OPTIONAL_VALUE", "");
  });

  it("trims spaces and line breaks around a value by default", async () => {
    await openCreate();
    const trim = document.querySelector<HTMLInputElement>(
      '[data-testid="secret-trim-spaces"] input',
    )!;
    expect(trim.checked).toBe(true);
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "API_TOKEN",
    );
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "  tok en-123 \n",
    );

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("API_TOKEN", "tok en-123");
  });

  it("asks for a value when trimming leaves nothing", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "SPACES",
    );
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "   ",
    );

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain(
      "Enter a value or select Use empty value.",
    );
  });

  it("keeps whitespace when trimming is off", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "SPACES",
    );
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "   ",
    );
    document
      .querySelector<HTMLInputElement>(
        '[data-testid="secret-trim-spaces"] input',
      )!
      .click();
    await nextTick();

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("SPACES", "   ");
  });

  /** Waits until the picked file has been read and shows as a chip. */
  const fileRead = () =>
    vi.waitFor(() =>
      expect(
        document.querySelector('[data-testid="secret-file-chip"]'),
      ).not.toBeNull(),
    );

  it("suggests a key from a picked file's name", async () => {
    await openCreate();

    await pickFiles(new File(["pem"], "server.pem"));

    await vi.waitFor(() =>
      expect(
        document.querySelector<HTMLInputElement>('input[name="key"]')!.value,
      ).toBe("SERVER_PEM"),
    );
  });

  it("saves a picked text file with its file tag", async () => {
    await openCreate();
    const pem =
      "-----BEGIN CERTIFICATE-----\nMIIB\n-----END CERTIFICATE-----\n";
    await pickFiles(new File([pem], "server.pem"));
    await fileRead();

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("SERVER_PEM", pem, {
      name: "server.pem",
      encoding: "text",
    });
  });

  it("saves a binary file as base64 with its file tag", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "ANDROID_KEYSTORE",
    );
    const bytes = new Uint8Array([0xfe, 0xed, 0xfe, 0xed, 0x00, 0x02]);
    await pickFiles(new File([bytes], "release.jks"));
    await fileRead();

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith(
      "ANDROID_KEYSTORE",
      btoa(String.fromCharCode(...bytes)),
      { name: "release.jks", encoding: "base64" },
    );
  });

  it("keeps a typed key when a file is picked", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "ANDROID_KEYSTORE",
    );

    await pickFiles(new File(["bytes"], "release.jks"));
    await fileRead();

    expect(
      document.querySelector<HTMLInputElement>('input[name="key"]')!.value,
    ).toBe("ANDROID_KEYSTORE");
  });

  it("keeps what was typed when a file is refused", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "typed-before",
    );

    await pickFiles(new File([""], "server.pem"));
    await vi.waitFor(() =>
      expect(
        document.querySelector('[data-testid="secret-file-error"]'),
      ).not.toBeNull(),
    );
    await chooseKind("text");

    expect(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!
        .value,
    ).toBe("typed-before");
  });

  it("lets a file take the place of an empty value, and back", async () => {
    await openCreate();
    const checkbox = useEmptyValueBox;
    const value = () =>
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]');
    inputValue(value()!, "draft-secret");
    checkbox()!.click();
    await nextTick();

    // "Use empty value" belongs to Text, so File hides it.
    await pickFiles(new File(["token"], "token.txt"));
    await vi.waitFor(() =>
      expect(
        document.querySelector('[data-testid="secret-file-chip"]'),
      ).not.toBeNull(),
    );
    expect(checkbox()).toBeUndefined();

    Array.from(
      document.querySelectorAll<HTMLButtonElement>(
        '[data-testid="secret-file-drop"] button',
      ),
    )
      .find((item) => item.textContent?.trim() === "Remove")!
      .click();
    await nextTick();
    expect(
      document.querySelector('[data-testid="secret-file-chip"]'),
    ).toBeNull();

    await chooseKind("text");
    expect(checkbox()!.checked).toBe(false);
    expect(value()!.disabled).toBe(false);
    expect(value()!.value).toBe("draft-secret");
  });

  it("says when the key already exists before it saves a new version", async () => {
    await openCreate([API_KEY]);

    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "API_KEY",
    );
    await nextTick();

    expect(
      document.querySelector('[data-testid="secret-key-exists"]')?.textContent,
    ).toContain("API_KEY already exists. Saving adds v4.");
  });

  it("closes with Cancel", async () => {
    await openCreate();

    button("Cancel")!.click();
    await nextTick();

    expect(closed).toHaveBeenCalledTimes(1);
  });

  it("refuses a key the server wouldn't take", async () => {
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "1BAD KEY",
    );
    inputValue(
      document.querySelector<HTMLTextAreaElement>("textarea")!,
      "value",
    );
    button("Save secret")!.click();
    await nextTick();

    expect(document.body.textContent).toContain("Use 1 to 128 characters.");
    expect(save).not.toHaveBeenCalled();
  });

  it("takes a key with each character the Key hint allows", async () => {
    await openCreate();
    const key = document.querySelector<HTMLInputElement>('input[name="key"]')!;
    // DbInput puts its hint under its root, three levels above the input.
    const hint =
      key.parentElement!.parentElement!.parentElement!.querySelector(
        "p",
      )!.textContent!;
    const allowed = [...hint.matchAll(/'(.)'/g)].map((match) => match[1]);
    expect(allowed.length).toBeGreaterThan(0);

    for (const character of allowed) {
      save.mockClear();
      await openCreate();
      inputValue(
        document.querySelector<HTMLInputElement>('input[name="key"]')!,
        `MY${character}KEY`,
      );
      inputValue(
        document.querySelector<HTMLTextAreaElement>("textarea")!,
        "value",
      );
      button("Save secret")!.click();
      await nextTick();
      expect(save).toHaveBeenCalledWith(`MY${character}KEY`, "value");
    }
  });
});

describe("SecretFormDialog edit", () => {
  it("trims a new value by default", async () => {
    await openEdit(API_KEY);
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      " rotated-key\n",
    );

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("API_KEY", "rotated-key");
  });

  const fileTagWarning = () =>
    document.querySelector('[data-testid="secret-file-tag-warning"]');

  /** Opens the edit form of a file secret and types a value over it. */
  async function typeOverFile(): Promise<void> {
    await openEdit(TLS_CERT);
    await chooseKind("text");
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "pasted",
    );
    await nextTick();
  }

  it("opens a file secret's form on File, ready for its replacement", async () => {
    await openEdit(TLS_CERT);

    expect(
      document.querySelector('[data-testid="secret-file-drop"]'),
    ).not.toBeNull();
  });

  it("warns that a typed value removes the file tag", async () => {
    await openEdit(TLS_CERT);
    await chooseKind("text");
    expect(fileTagWarning()).toBeNull();

    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "pasted",
    );
    await nextTick();

    expect(fileTagWarning()).not.toBeNull();
  });

  it("drops the file tag warning once a file is picked again", async () => {
    await typeOverFile();

    await pickFiles(new File(["new"], "new.pem"));

    await vi.waitFor(() => expect(fileTagWarning()).toBeNull());
  });

  it("saves a new file over a file secret with its tag", async () => {
    await openEdit(TLS_CERT);
    await pickFiles(new File(["new"], "new.pem"));
    await vi.waitFor(() =>
      expect(
        document.querySelector('[data-testid="secret-file-chip"]'),
      ).not.toBeNull(),
    );

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("TLS_CERT", "new", {
      name: "new.pem",
      encoding: "text",
    });
  });

  it.each([
    ["left empty", ""],
    ["only spaces, trimmed away", "   \n"],
  ])("refuses a new value %s, like Add secret", async (_case, typed) => {
    await openEdit(API_KEY);
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      typed,
    );

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain(
      "Enter a value or select Use empty value.",
    );
  });

  it("saves an empty new version once Use empty value is ticked", async () => {
    await openEdit(API_KEY);
    const box = useEmptyValueBox();
    expect(box).toBeInstanceOf(HTMLInputElement);
    box!.click();
    await nextTick();

    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("API_KEY", "");
  });

  it("warns that an empty value removes the file tag", async () => {
    await openEdit(TLS_CERT);
    await chooseKind("text");
    const box = useEmptyValueBox();
    expect(box).toBeInstanceOf(HTMLInputElement);
    box!.click();
    await nextTick();

    expect(
      document.querySelector('[data-testid="secret-file-tag-warning"]'),
    ).not.toBeNull();
  });

  it("asks for the history of the secret it edits", async () => {
    await openEdit(API_KEY);

    button("See history")!.click();

    expect(historyOpened).toHaveBeenCalledWith("API_KEY");
  });
});

describe("SecretFormDialog references", () => {
  it("suggests the reference keys in the Value field, but not the key typed", async () => {
    state.referenceKeys = ["API_KEY", "DB_USER"];
    await openCreate();
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      "DB_USER",
    );
    await nextTick();
    const field = document.querySelector<HTMLTextAreaElement>(
      'textarea[name="value"]',
    )!;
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

  it("offers the other reference keys in the edit form", async () => {
    state.referenceKeys = ["API_KEY", "DB_USER"];
    await openEdit(API_KEY);
    const field = document.querySelector<HTMLTextAreaElement>(
      'textarea[name="value"]',
    )!;
    field.focus();
    field.value = "${";
    field.setSelectionRange(2, 2);
    field.dispatchEvent(new Event("input", { bubbles: true }));
    await nextTick();

    const options = Array.from(
      document.querySelectorAll('[role="option"]'),
    ).map((option) => option.textContent?.trim());
    expect(options).toEqual(["DB_USER"]);
  });

  it("keeps the plain Value box while references are off", async () => {
    await openCreate();

    expect(document.querySelector('textarea[name="value"]')).not.toBeNull();
    expect(
      document.querySelector('[data-testid="secret-value-field"]'),
    ).toBeNull();
  });
});

describe("SecretFormDialog save errors", () => {
  /** Opens the edit form of API_KEY with a new value typed. */
  async function openEditTyped(): Promise<void> {
    await openEdit(API_KEY);
    inputValue(
      document.querySelector<HTMLTextAreaElement>('textarea[name="value"]')!,
      "rotated",
    );
  }

  it.each([
    [
      new ApiError(400, { REQUEST_INVALID: "bad" }),
      "Keys may use letters, numbers, and '_', and cannot start with a number.",
    ],
    [
      new ApiError(400, { SECRET_FILE_INVALID: "bad" }),
      "The server couldn't store that file.",
    ],
    [
      new ApiError(413, { SECRET_VALUE_TOO_LARGE: "big" }),
      "That is too large. A secret can hold up to 64 KB.",
    ],
    [new Error("offline"), "The secret could not be saved."],
  ])("explains a failed save (%s)", async (cause, message) => {
    await openEditTyped();
    save.mockRejectedValueOnce(cause);
    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await vi.waitFor(() =>
      expect(document.body.textContent).toContain(message),
    );
  });

  /** Submits the open edit form and returns how to fail that save. */
  async function saveThatHangs(): Promise<(cause: unknown) => void> {
    await openEditTyped();
    let fail!: (cause: unknown) => void;
    save.mockReturnValueOnce(
      new Promise((_resolve, reject) => (fail = reject)),
    );
    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
    await nextTick();
    return fail;
  }

  it("keeps the form open while it saves", async () => {
    await saveThatHangs();

    document
      .querySelector('[role="dialog"][aria-label="Update secret"]')!
      .parentElement!.dispatchEvent(new MouseEvent("mousedown"));
    await nextTick();

    expect(document.querySelector('textarea[name="value"]')).not.toBeNull();
  });

  it("drops a save error that lands after the form closed", async () => {
    const fail = await saveThatHangs();
    const errors = vi.fn();
    app!.config.errorHandler = errors;
    [...document.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')]
      .find((element) => element.textContent?.includes("See history"))!
      .click();
    await nextTick();

    fail(new Error("offline"));
    await nextTick();
    await nextTick();

    expect(errors).not.toHaveBeenCalled();
  });
});

describe("SecretFormDialog generate", () => {
  /** Picks Generate under Text, and a kind when one is given. */
  async function chooseGenerate(kind?: string): Promise<void> {
    document
      .querySelector<HTMLButtonElement>('button[data-value="generate"]')!
      .click();
    await nextTick();
    if (!kind) return;
    const select = document.querySelector("select")!;
    select.value = kind;
    select.dispatchEvent(new Event("change"));
    await nextTick();
  }

  function typeKey(key: string): void {
    inputValue(
      document.querySelector<HTMLInputElement>('input[name="key"]')!,
      key,
    );
  }

  function submit(): void {
    document.querySelector<HTMLFormElement>("form")?.requestSubmit();
  }

  it("generates a Token by default and sends no value", async () => {
    await openCreate();
    typeKey("SESSION_SECRET");
    await chooseGenerate();

    submit();

    await vi.waitFor(() =>
      expect(generate).toHaveBeenCalledWith("SESSION_SECRET", {
        format: "base62",
        bytes: 32,
      }),
    );
    expect(save).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(state.target).toBeNull());
  });

  it("generates the kind picked", async () => {
    await openCreate();
    typeKey("PAYLOAD_KEY");
    await chooseGenerate("aes-128");

    submit();

    await vi.waitFor(() =>
      expect(generate).toHaveBeenCalledWith("PAYLOAD_KEY", {
        format: "base64",
        bytes: 16,
      }),
    );
  });

  it("still refuses a key the server wouldn't take", async () => {
    await openCreate();
    typeKey("1_BAD");
    await chooseGenerate();

    submit();
    await nextTick();

    expect(generate).not.toHaveBeenCalled();
    expect(document.body.textContent).toContain("Use 1 to 128 characters.");
  });

  it("names the button after what saving does", async () => {
    await openCreate();
    await chooseGenerate();
    expect(button("Generate and save")).toBeDefined();
    app?.unmount();
    app = null;

    await openEdit(API_KEY);
    await chooseGenerate();
    expect(button("Generate new value")).toBeDefined();
  });

  it("warns when rotating that running apps keep the old value", async () => {
    const warning = () =>
      document.querySelector('[data-testid="secret-rotate-warning"]');
    await openEdit(API_KEY);
    expect(warning()).toBeNull();

    await chooseGenerate();

    expect(warning()).not.toBeNull();
  });

  it("doesn't warn about running apps when adding a secret", async () => {
    await openCreate();

    await chooseGenerate();

    expect(
      document.querySelector('[data-testid="secret-rotate-warning"]'),
    ).toBeNull();
  });

  it("hides Trim whitespace while generating", async () => {
    await openCreate();

    await chooseGenerate();

    expect(
      document.querySelector('[data-testid="secret-trim-spaces"]'),
    ).toBeNull();
  });

  it("saves a file picked after choosing Generate, without generating", async () => {
    await openCreate();
    await chooseGenerate();
    await pickFiles(new File(["pem"], "server.pem"));
    await vi.waitFor(() =>
      expect(
        document.querySelector('[data-testid="secret-file-chip"]'),
      ).not.toBeNull(),
    );

    submit();
    await nextTick();

    expect(save).toHaveBeenCalledWith("SERVER_PEM", "pem", {
      name: "server.pem",
      encoding: "text",
    });
    expect(generate).not.toHaveBeenCalled();
  });

  it("rotates a secret to a new value of the kind picked", async () => {
    await openEdit(API_KEY);
    await chooseGenerate("hex");

    submit();

    await vi.waitFor(() =>
      expect(generate).toHaveBeenCalledWith("API_KEY", {
        format: "hex",
        bytes: 32,
      }),
    );
  });

  it("warns that a generated value removes the file tag", async () => {
    await openEdit(TLS_CERT);
    await chooseKind("text");
    expect(
      document.querySelector('[data-testid="secret-file-tag-warning"]'),
    ).toBeNull();

    await chooseGenerate();

    expect(
      document.querySelector('[data-testid="secret-file-tag-warning"]'),
    ).not.toBeNull();
  });

  it("keeps the form open and says so when generating fails", async () => {
    await openEdit(API_KEY);
    await chooseGenerate();
    generate.mockRejectedValueOnce(new Error("offline"));

    submit();

    await vi.waitFor(() =>
      expect(document.body.textContent).toContain(
        "The secret could not be saved.",
      ),
    );
    expect(state.target).not.toBeNull();
  });
});
