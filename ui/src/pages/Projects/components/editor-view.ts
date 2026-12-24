import { effectScope, ref, watch, type Ref } from "vue";

const STORAGE_KEY = "dopbase.editor";

/** The smallest code area, in px. Matches its `min-h-[12rem]`. */
export const MIN_EDITOR_HEIGHT = 192;

/**
 * The tallest code area, in px. Fixed, and taller than any window, so a height
 * chosen on a big screen survives a visit from a small one.
 */
export const MAX_EDITOR_HEIGHT = 4000;

/** How the `.env` editor looks. Kept in this browser, for every environment. */
export interface EditorView {
  wrap: Ref<boolean>;
  /** The code area's height in px, or null to follow the text. */
  height: Ref<number | null>;
}

export function clampEditorHeight(px: number): number {
  return Math.min(
    MAX_EDITOR_HEIGHT,
    Math.max(MIN_EDITOR_HEIGHT, Math.round(px)),
  );
}

function readStored(): Record<string, unknown> {
  try {
    const parsed: unknown = JSON.parse(
      localStorage.getItem(STORAGE_KEY) ?? "null",
    );
    return typeof parsed === "object" && parsed !== null ? { ...parsed } : {};
  } catch {
    return {};
  }
}

function createView(): EditorView {
  const stored = readStored();
  const wrap = ref(stored.wrap !== false);
  const height = ref(
    typeof stored.height === "number" && stored.height >= MIN_EDITOR_HEIGHT
      ? clampEditorHeight(stored.height)
      : null,
  );
  watch([wrap, height], () => {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({ wrap: wrap.value, height: height.value }),
      );
    } catch {
      // Private windows can refuse storage; the view then lasts until the
      // page is closed.
    }
  });
  return { wrap, height };
}

let view: EditorView | null = null;

/**
 * The view every editor on the page shares, saved again whenever it changes.
 * Its scope is detached: the first caller is often the loading placeholder, and
 * saving must go on after that one is gone.
 */
export function useEditorView(): EditorView {
  view ??= effectScope(true).run(createView)!;
  return view;
}
