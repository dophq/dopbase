import { ref, watch, type Ref } from "vue";

const STORAGE_KEY = "dopbase.editor";

/** The smallest code area, in px. Matches its `min-h-[12rem]`. */
export const MIN_EDITOR_HEIGHT = 192;

/** How the `.env` editor looks. Kept in this browser, for every environment. */
export interface EditorView {
  wrap: Ref<boolean>;
  /** The code area's height in px, or null to follow the text. */
  height: Ref<number | null>;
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

/** The saved view, saved again whenever it changes. */
export function useEditorView(): EditorView {
  const stored = readStored();
  const wrap = ref(stored.wrap !== false);
  const height = ref(
    typeof stored.height === "number" && stored.height >= MIN_EDITOR_HEIGHT
      ? stored.height
      : null,
  );
  watch([wrap, height], () => {
    try {
      localStorage.setItem(
        STORAGE_KEY,
        JSON.stringify({ wrap: wrap.value, height: height.value }),
      );
    } catch {
      // Private windows can refuse storage; the view just isn't remembered.
    }
  });
  return { wrap, height };
}
