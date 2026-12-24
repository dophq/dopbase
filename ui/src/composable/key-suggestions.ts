import { computed, nextTick, ref, useId, watch, type Ref } from "vue";
import { useAnchoredPopup } from "./anchored-popup";
import {
  insertReference,
  openReferenceAt,
  renameReference,
  suggestKeys,
} from "~/utils/secret-references";
import { isComposing, isUndoOrRedo, typeText } from "~/utils/type-text";

interface KeySuggestionsOptions {
  textarea: Ref<HTMLTextAreaElement | null>;
  /** Sits at the caret in the coloured copy. The list floats there. */
  marker: Ref<HTMLElement | null>;
  /** The element around the list. */
  popup: Ref<HTMLElement | null>;
  text: () => string;
  /** The keys to offer. None while references are off. */
  keys: () => readonly string[];
  /** Hands the owner a new text. */
  change: (text: string) => void;
}

/**
 * The keys offered after `${` in a text box, and the edits that go through
 * them. The `.env` editor and the Value box share it, and each draws the list
 * with `ReferenceSuggestions` at its own `marker`.
 *
 * The list opens from typing only, and moving the caret closes it. It takes
 * the arrow keys and Enter, so a list that opened as the caret passed through
 * a finished `${KEY}` would trap the caret there.
 */
export function useKeySuggestions(options: KeySuggestionsOptions) {
  const { textarea, marker, popup, text, keys, change } = options;
  const caret = ref(0);
  const active = ref(0);
  const focused = ref(false);
  const typing = ref(false);
  const listId = `${useId()}-suggestions`;

  const reference = computed(() =>
    focused.value && typing.value ? openReferenceAt(text(), caret.value) : null,
  );
  const suggestions = computed(() =>
    reference.value ? suggestKeys(reference.value.typed, keys()) : [],
  );
  const listOpen = computed(() => suggestions.value.length > 0);

  const { style: popupStyle, place } = useAnchoredPopup(
    marker,
    popup,
    listOpen,
  );
  watch([listOpen, caret, text], () => place(), { flush: "post" });

  function onCaretMove(): void {
    const el = textarea.value;
    if (!el) return;
    // The keyup and select events that follow typing report the same caret.
    if (el.selectionStart !== caret.value || el.selectionEnd !== caret.value)
      typing.value = false;
    caret.value = el.selectionStart;
    if (active.value >= suggestions.value.length) active.value = 0;
  }

  function onFocus(): void {
    focused.value = true;
    onCaretMove();
  }

  function onBlur(): void {
    focused.value = false;
    typing.value = false;
  }

  function onInput(event: Event): void {
    const el = event.target as HTMLTextAreaElement;
    typing.value = !isUndoOrRedo(event);
    active.value = 0;
    change(el.value);
    caret.value = el.selectionStart;
  }

  /** Changes the text in a way undo can take back, and puts the caret at `at`. */
  async function replaceText(next: string, at: number): Promise<void> {
    const el = textarea.value;
    if (!el) return;
    if (!typeText(el, next)) {
      change(next);
      await nextTick();
    }
    el.focus();
    el.setSelectionRange(at, at);
    caret.value = at;
    typing.value = false;
  }

  function pick(key: string): void {
    if (!reference.value) return;
    const next = insertReference(
      text(),
      caret.value,
      reference.value.from,
      key,
    );
    active.value = 0;
    void replaceText(next.text, next.caret);
  }

  /** Writes every `${from}` as `${to}`. */
  function useKey(from: string, to: string): void {
    const next = renameReference(text(), from, to, caret.value);
    void replaceText(next.text, next.caret);
  }

  /** Arrow keys, Enter, Tab and Escape while the list is open. */
  function onListKey(event: KeyboardEvent): boolean {
    if (!listOpen.value || isComposing(event)) return false;
    const count = suggestions.value.length;
    if (event.key === "ArrowDown") active.value = (active.value + 1) % count;
    else if (event.key === "ArrowUp")
      active.value = (active.value - 1 + count) % count;
    else if (event.key === "Enter" || event.key === "Tab")
      pick(suggestions.value[active.value]!);
    else if (event.key === "Escape") typing.value = false;
    else return false;
    event.preventDefault();
    return true;
  }

  return {
    caret,
    active,
    suggestions,
    listOpen,
    listId,
    popupStyle,
    onCaretMove,
    onFocus,
    onBlur,
    onInput,
    onListKey,
    pick,
    useKey,
    replaceText,
  };
}
