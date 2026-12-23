import { createApp, nextTick } from "vue";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useEditorView, type EditorView } from "./editor-view";

beforeEach(() => localStorage.clear());
afterEach(() => vi.unstubAllGlobals());

function read(): { wrap: boolean; height: number | null } {
  const { wrap, height } = useEditorView();
  return { wrap: wrap.value, height: height.value };
}

describe("useEditorView", () => {
  it("wraps and fills the window until told otherwise", () => {
    expect(read()).toEqual({ wrap: true, height: null });
  });

  it("opens the next editor with the view the last one had", async () => {
    const view = useEditorView();
    view.wrap.value = false;
    view.height.value = 400;
    await nextTick();

    expect(read()).toEqual({ wrap: false, height: 400 });
  });

  it.each([
    ["broken JSON", "{"],
    ["another type", '"tall"'],
    ["a height that isn't a number", '{"height":"400"}'],
    ["a height under the minimum", '{"height":10}'],
  ])("falls back to the defaults for %s", (_, stored) => {
    localStorage.setItem("dopbase.editor", stored);

    expect(read()).toEqual({ wrap: true, height: null });
  });

  /** Private windows can refuse every read and write. */
  function refuseStorage() {
    const refuse = vi.fn(() => {
      throw new Error("denied");
    });
    vi.stubGlobal("localStorage", { getItem: refuse, setItem: refuse });
    return refuse;
  }

  it("opens with the defaults when the browser refuses to read", () => {
    refuseStorage();

    expect(read()).toEqual({ wrap: true, height: null });
  });

  it("doesn't report an error when the browser refuses to save", async () => {
    const refuse = refuseStorage();
    let view!: EditorView;
    const app = createApp({
      setup() {
        view = useEditorView();
        return () => null;
      },
    });
    const onError = vi.fn();
    app.config.errorHandler = onError;
    app.mount(document.createElement("div"));
    refuse.mockClear();

    view.height.value = 300;
    await nextTick();

    expect(refuse).toHaveBeenCalledOnce();
    expect(onError).not.toHaveBeenCalled();
    app.unmount();
  });
});
