import { createApp, h, nextTick, reactive } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const clipboard = vi.hoisted(() => ({
  copyText: vi.fn<(value: string) => Promise<boolean>>(),
}));
vi.mock("~/utils/clipboard", () => clipboard);

import GeneratorSheet from "./GeneratorSheet.vue";

let app: ReturnType<typeof createApp> | null = null;
const props = reactive<{ open: boolean; line: number | null }>({
  open: true,
  line: 8,
});
const onInsert = vi.fn<(value: string) => void>();

beforeEach(() => {
  props.open = true;
  props.line = 8;
  onInsert.mockReset();
  clipboard.copyText.mockReset().mockResolvedValue(true);
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp({ render: () => h(GeneratorSheet, { ...props, onInsert }) });
  app.mount(host);
});

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.replaceChildren();
});

function find<T extends HTMLElement = HTMLButtonElement>(id: string): T {
  return document.querySelector<T>(`[data-testid="generator-${id}"]`)!;
}

const shown = () => find("value").textContent;

async function setField(
  selector: string,
  value: string,
  event: "input" | "change",
): Promise<void> {
  const field = document.querySelector<HTMLInputElement>(selector)!;
  field.value = value;
  field.dispatchEvent(new Event(event, { bubbles: true }));
  await nextTick();
}
const setKind = (id: string) => setField("select", id, "change");
const setLength = (length: string) =>
  setField('input[type="number"]', length, "input");

async function setSymbols(on: boolean): Promise<void> {
  const box = document.querySelector<HTMLInputElement>(
    'input[type="checkbox"]',
  )!;
  box.checked = on;
  box.dispatchEvent(new Event("change", { bubbles: true }));
  await nextTick();
}

async function click(id: string): Promise<void> {
  find(id).click();
  await nextTick();
  await nextTick();
}

describe("GeneratorSheet", () => {
  it("opens with a 32-character password", () => {
    expect(shown()).toMatch(/^[-0-9A-Za-z_.~!*]{32}$/);
  });

  it("makes a value of the kind picked", async () => {
    await setKind("hex");

    expect(shown()).toMatch(/^[0-9a-f]{64}$/);
  });

  it("makes a password of the length and characters asked for", async () => {
    await setLength("128");
    await setSymbols(false);

    expect(shown()).toMatch(/^[0-9A-Za-z]{128}$/);
  });

  it("makes another value on refresh", async () => {
    const first = shown();

    await click("refresh");

    expect(shown()).toHaveLength(32);
    expect(shown()).not.toBe(first);
  });

  it.each(["15", "129", "", "20.5"])(
    "makes no value for a length of %j",
    async (length) => {
      await setLength(length);

      expect(shown()).toBe("");
      expect(find("copy").disabled).toBe(true);
      expect(find("insert").disabled).toBe(true);
      expect(
        document
          .querySelector('input[type="number"]')!
          .getAttribute("aria-invalid"),
      ).toBe("true");
    },
  );

  it("inserts the value it shows", async () => {
    const value = shown();

    await click("insert");

    expect(onInsert).toHaveBeenCalledExactlyOnceWith(value);
  });

  it("can only copy when no line was picked", async () => {
    props.line = null;
    await nextTick();

    expect(find("insert").disabled).toBe(true);
    expect(find("copy").disabled).toBe(false);
  });

  it("copies the value it shows and confirms it until the value changes", async () => {
    await click("copy");
    expect(clipboard.copyText).toHaveBeenCalledExactlyOnceWith(shown());
    expect(find("copy").textContent?.trim()).toBe("Copied");

    await click("refresh");
    expect(find("copy").textContent?.trim()).toBe("Copy");
  });

  it("says when the browser blocks the copy", async () => {
    clipboard.copyText.mockResolvedValue(false);

    await click("copy");

    expect(find("copy-blocked")).not.toBeNull();
    expect(find("copy").textContent?.trim()).toBe("Copy");
  });

  it("keeps the choices but not the value for the next time", async () => {
    await setLength("64");
    await setSymbols(false);
    const first = shown();

    props.open = false;
    await nextTick();
    props.open = true;
    await nextTick();

    expect(shown()).toMatch(/^[0-9A-Za-z]{64}$/);
    expect(shown()).not.toBe(first);
  });
});
