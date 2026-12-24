import { createApp, nextTick } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { EditorView } from "./editor-view";

beforeEach(() => {
  localStorage.clear();
  vi.resetModules();
});
afterEach(() => vi.unstubAllGlobals());

/** A page load: the view is made again from what the browser saved. */
async function openPage(): Promise<EditorView> {
  vi.resetModules();
  const { useEditorView } = await import("./editor-view");
  return useEditorView();
}

async function read(): Promise<{ wrap: boolean; height: number | null }> {
  const { wrap, height } = await openPage();
  return { wrap: wrap.value, height: height.value };
}

describe("useEditorView", () => {
  it("wraps and fits the text until told otherwise", async () => {
    expect(await read()).toEqual({ wrap: true, height: null });
  });

  it("is remembered by the browser", async () => {
    const view = await openPage();
    view.wrap.value = false;
    view.height.value = 400;
    await nextTick();

    expect(await read()).toEqual({ wrap: false, height: 400 });
  });

  it("is still saved once the component that asked first is gone", async () => {
    const { useEditorView } = await import("./editor-view");
    const app = createApp({
      setup() {
        useEditorView();
        return () => null;
      },
    });
    app.mount(document.createElement("div"));
    app.unmount();

    useEditorView().wrap.value = false;
    await nextTick();

    expect(await read()).toEqual({ wrap: false, height: null });
  });

  it.each([
    ["broken JSON", "{"],
    ["another type", '"tall"'],
    ["a height that isn't a number", '{"height":"400"}'],
    ["a height under the minimum", '{"height":10}'],
  ])("falls back to the defaults for %s", async (_, stored) => {
    localStorage.setItem("dopbase.editor", stored);

    expect(await read()).toEqual({ wrap: true, height: null });
  });

  it("cuts a saved height down to the maximum", async () => {
    localStorage.setItem("dopbase.editor", '{"height":1000000}');

    expect(await read()).toEqual({ wrap: true, height: 4000 });
  });

  /** Private windows can refuse every read and write. */
  function refuseStorage(): void {
    const refuse = () => {
      throw new Error("denied");
    };
    vi.stubGlobal("localStorage", { getItem: refuse, setItem: refuse });
  }

  it("opens with the defaults when the browser refuses to read", async () => {
    refuseStorage();

    expect(await read()).toEqual({ wrap: true, height: null });
  });

  it("lasts until the page is closed when the browser refuses to save", async () => {
    refuseStorage();
    const { useEditorView } = await import("./editor-view");
    const first = useEditorView();
    first.wrap.value = false;
    first.height.value = 400;
    await nextTick();

    const next = useEditorView();

    expect([next.wrap.value, next.height.value]).toEqual([false, 400]);
  });
});
