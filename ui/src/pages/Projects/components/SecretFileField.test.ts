import { createApp, h, nextTick, ref } from "vue";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { SecretFileDraft, SecretValueKind } from "~/utils/file-secret";
import SecretFileField from "./SecretFileField.vue";

let app: ReturnType<typeof createApp> | null = null;
const kind = ref<SecretValueKind>("text");
const textSource = ref<"type" | "generate">("type");
const generateKind = ref("token");
const onUpdateFile = vi.fn();
const onUpdateValue = vi.fn();

function mountField(hint: string | null = null): void {
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp(() =>
    h(SecretFileField, {
      kind: kind.value,
      textSource: textSource.value,
      generateKind: generateKind.value,
      modelValue: "",
      file: null as SecretFileDraft | null,
      hint,
      "onUpdate:kind": (next: SecretValueKind) => (kind.value = next),
      "onUpdate:textSource": (next: "type" | "generate") =>
        (textSource.value = next),
      "onUpdate:generateKind": (next: string) => (generateKind.value = next),
      "onUpdate:modelValue": onUpdateValue,
      "onUpdate:file": onUpdateFile,
    }),
  );
  app.mount(host);
}

function drop(target: Element, files: File[]): void {
  const event = new Event("drop", { bubbles: true, cancelable: true });
  Object.defineProperty(event, "dataTransfer", { value: { files } });
  target.dispatchEvent(event);
}

afterEach(() => {
  app?.unmount();
  app = null;
  kind.value = "text";
  textSource.value = "type";
  generateKind.value = "token";
  document.body.innerHTML = "";
  vi.clearAllMocks();
});

describe("SecretFileField", () => {
  it("reports a typed value", () => {
    mountField();
    const textarea = document.querySelector("textarea")!;

    textarea.value = "typed";
    textarea.dispatchEvent(new Event("input"));

    expect(onUpdateValue).toHaveBeenCalledWith("typed");
  });

  it("ignores a drop with no files on the text box", async () => {
    mountField();

    drop(document.querySelector("textarea")!, []);
    await nextTick();

    expect(kind.value).toBe("text");
    expect(onUpdateFile).not.toHaveBeenCalled();
  });

  it("switches to File and takes a file dropped on the text box", async () => {
    mountField();

    drop(document.querySelector("textarea")!, [
      new File(["pem"], "server.pem"),
    ]);

    await vi.waitFor(() =>
      expect(onUpdateFile).toHaveBeenCalledWith(
        expect.objectContaining({ name: "server.pem" }),
      ),
    );
    expect(kind.value).toBe("file");
  });

  it("switches to File and takes a file dropped on the Generate panel", async () => {
    textSource.value = "generate";
    mountField();

    drop(document.querySelector('[data-testid="secret-generate"]')!, [
      new File(["pem"], "server.pem"),
    ]);

    await vi.waitFor(() =>
      expect(onUpdateFile).toHaveBeenCalledWith(
        expect.objectContaining({ name: "server.pem" }),
      ),
    );
    expect(kind.value).toBe("file");
  });

  it("shows the hint under the upload box", () => {
    kind.value = "file";
    mountField("Shown under the box.");

    expect(
      document.querySelector('[data-testid="secret-file-field"]')?.textContent,
    ).toContain("Shown under the box.");
  });

  it("reports the radio choices", async () => {
    mountField();
    document
      .querySelector<HTMLInputElement>('input[value="file"]')!
      .dispatchEvent(new Event("change"));
    await nextTick();
    expect(kind.value).toBe("file");
    document
      .querySelector<HTMLInputElement>('input[value="text"]')!
      .dispatchEvent(new Event("change"));
    expect(kind.value).toBe("text");
  });

  it("swaps the value box for the Kind select under Generate", async () => {
    mountField();
    const generate = () =>
      document.querySelector('[data-testid="secret-generate"]');
    expect(generate()).toBeNull();

    document
      .querySelector<HTMLButtonElement>('button[data-value="generate"]')!
      .click();
    await nextTick();

    expect(textSource.value).toBe("generate");
    expect(generate()).not.toBeNull();
    expect(document.querySelector("textarea")).toBeNull();
  });

  it("reports the kind picked and explains it in the note", async () => {
    textSource.value = "generate";
    mountField();
    const select = document.querySelector("select")!;

    select.value = "hex";
    select.dispatchEvent(new Event("change"));
    await nextTick();

    expect(generateKind.value).toBe("hex");
    expect(
      document.querySelector('[data-testid="secret-kind-about"]')?.textContent,
    ).toContain("expects a hex string");
  });
});
