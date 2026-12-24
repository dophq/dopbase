<script setup lang="ts">
import { DbExpand } from "~/components/ui";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  clampEditorHeight,
  MAX_EDITOR_HEIGHT,
  MIN_EDITOR_HEIGHT,
  useEditorView,
} from "./editor-view";
import ReferenceSuggestions from "./ReferenceSuggestions.vue";
import { useKeySuggestions } from "~/composable/key-suggestions";
import { highlightEnvContent, type EnvTokenType } from "~/utils/env-highlight";
import type { EnvFileIssue } from "~/utils/env-file";
import {
  closestKey,
  referenceSegments,
  unknownReferences,
} from "~/utils/secret-references";
import { isComposing } from "~/utils/type-text";

/**
 * EnvFileEditor — a lightweight, dependency-free `.env` editor.
 *
 * A transparent textarea sits on top of a tokenized highlight overlay. Both
 * layers share identical typography and wrapping so they stay aligned. The
 * overlay rows embed the line-number gutter, so wrapped lines keep the
 * gutter aligned. Malformed lines are highlighted and listed below.
 * Presentation-only: content is owned by the parent via v-model.
 *
 * The editor grows with its text until it reaches the window's end, then the
 * code area scrolls. The outer box is that room: it takes the space left on the
 * page, so every element around it must be a flex column. `data-fill-page`
 * turns the page's content column into one (see Project.page.vue). The slot
 * sits in the room too, right under the editor.
 */
const props = withDefaults(
  defineProps<{
    modelValue: string;
    issues?: EnvFileIssue[];
    disabled?: boolean;
    ariaLabel?: string;
    placeholder?: string;
    /** Filename shown in the editor tab. */
    filename?: string;
    /** Contextual subtitle (e.g. the environment name) in the tab. */
    subtitle?: string;
    /** Marks the buffer as modified — drives the tab's dirty dot. */
    dirty?: boolean;
    /**
     * Whether the server fills in `${KEY}` references: colours them,
     * suggests keys after `${` and notes names that match no key. The keys
     * are the ones in the draft itself.
     */
    references?: boolean;
    /** The environment the draft belongs to, for the notes. */
    environmentName?: string;
  }>(),
  {
    issues: () => [],
    disabled: false,
    ariaLabel: "Edit .env content",
    placeholder: "",
    filename: ".env",
    subtitle: "",
    dirty: false,
    references: false,
    environmentName: "",
  },
);

const emit = defineEmits<{
  "update:modelValue": [value: string];
  /** Cmd/Ctrl+S pressed — the parent owns the save flow. */
  save: [];
}>();

/** Gutter width in `ch` units. The textarea's left padding must match. */
const GUTTER_CH = 6;
const MAX_SHOWN_ISSUES = 8;

const lineTokens = computed(() => highlightEnvContent(props.modelValue));
const errorLines = computed(() => new Set(props.issues.map((i) => i.line)));
const visibleIssues = computed(() => props.issues.slice(0, MAX_SHOWN_ISSUES));
const hiddenIssueCount = computed(() =>
  Math.max(0, props.issues.length - MAX_SHOWN_ISSUES),
);

/** Lines that declare a key — the status bar's key count. */
const keyCount = computed(
  () =>
    lineTokens.value.filter((tokens) =>
      tokens.some((token) => token.type === "key"),
    ).length,
);

/** Keys the draft declares: what a reference in it can name. */
const draftKeys = computed(
  () =>
    new Set(
      lineTokens.value.flatMap((tokens) =>
        tokens.filter((token) => token.type === "key").map((t) => t.text),
      ),
    ),
);

type DisplayType = EnvTokenType | "reference";

/**
 * The tokens as shown: with references on, a value is split so the
 * references that resolve get their own colour. The text is unchanged.
 */
const displayTokens = computed(() =>
  lineTokens.value.map((tokens) =>
    tokens.flatMap((token): Array<{ text: string; type: DisplayType }> => {
      if (
        !props.references ||
        (token.type !== "value" && token.type !== "quote")
      )
        return [token];
      return referenceSegments(token.text, draftKeys.value).map((part) => ({
        text: part.text,
        type: part.kind === "reference" ? "reference" : token.type,
      }));
    }),
  ),
);

/** `${NAME}` in a value that matches no key in the draft, by line. */
const unknownNames = computed(() => {
  if (!props.references) return [];
  const found: Array<{ line: number; name: string; closest: string | null }> =
    [];
  const keys = [...draftKeys.value];
  lineTokens.value.forEach((tokens, index) => {
    const text = tokens
      .filter((token) => token.type === "value" || token.type === "quote")
      .map((token) => token.text)
      .join("");
    for (const name of unknownReferences(text, draftKeys.value))
      found.push({ line: index + 1, name, closest: closestKey(name, keys) });
  });
  return found.slice(0, MAX_SHOWN_ISSUES);
});

const { wrap, height } = useEditorView();

/** Both layers take the same layout, or the caret drifts off the text. */
const textLayout = computed(() =>
  wrap.value
    ? "code-wrap whitespace-pre-wrap break-words"
    : "whitespace-pre pr-[1ch]",
);

const tokenClass: Record<DisplayType, string> = {
  plain: "text-ink",
  comment: "text-ink-faint italic",
  export: "text-ink-faint",
  key: "text-accent-strong",
  equals: "text-ink-faint",
  value: "text-ink-strong",
  quote: "text-ok",
  error: "text-crit underline decoration-crit/60 underline-offset-2",
  reference: "text-accent-strong",
};

const textarea = ref<HTMLTextAreaElement | null>(null);
const popup = ref<HTMLElement | null>(null);
const marker = ref<HTMLElement | null>(null);
// The marker sits inside the loop over lines, so it is set by a function.
function setMarker(element: unknown): void {
  marker.value = element instanceof HTMLElement ? element : null;
}

/** Whether someone put the caret in this text, so an insert has a place. */
const caretPlaced = ref(false);
/** The text as this editor last had it, to tell a change made outside it. */
let ownText = props.modelValue;

function change(text: string): void {
  ownText = text;
  emit("update:modelValue", text);
}

// Text set from outside, such as Revert, makes the browser move the caret to
// the end. Nobody chose that place.
watch(
  () => props.modelValue,
  (text) => {
    if (text !== ownText) caretPlaced.value = false;
    ownText = text;
  },
);

/** The keys a reference on the caret's line can name: every key but its own. */
function offeredKeys(): string[] {
  if (!props.references) return [];
  const own = lineTokens.value[caretLine.value - 1]?.find(
    (token) => token.type === "key",
  )?.text;
  return [...draftKeys.value].filter((key) => key !== own);
}

const {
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
} = useKeySuggestions({
  textarea,
  marker,
  popup,
  text: () => props.modelValue,
  keys: offeredKeys,
  change,
});

/** The lines up to the caret, for the status bar and the highlighted line. */
const linesToCaret = computed(() =>
  props.modelValue.slice(0, caret.value).split("\n"),
);
const caretLine = computed(() => linesToCaret.value.length);
const caretCol = computed(() => linesToCaret.value.at(-1)!.length + 1);

/** The caret's line cut at the caret, while the list is open. */
const caretLineParts = computed(() => {
  if (!listOpen.value) return null;
  const tokens = displayTokens.value[caretLine.value - 1] ?? [];
  const before: Array<{ text: string; type: DisplayType }> = [];
  const after: Array<{ text: string; type: DisplayType }> = [];
  let at = 0;
  const column = caretCol.value - 1;
  for (const token of tokens) {
    const end = at + token.text.length;
    if (end <= column) before.push(token);
    else if (at >= column) after.push(token);
    else {
      before.push({ ...token, text: token.text.slice(0, column - at) });
      after.push({ ...token, text: token.text.slice(column - at) });
    }
    at = end;
  }
  return { before, after };
});

function placeCaret(): void {
  caretPlaced.value = true;
  onCaretMove();
}

function onKeydown(event: KeyboardEvent): void {
  if (isComposing(event) || onListKey(event)) return;
  // Save shortcut — the universal editor reflex.
  if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "s") {
    event.preventDefault();
    emit("save");
    return;
  }
  if (event.key !== "Tab" || props.disabled) return;
  event.preventDefault();
  const el = event.target as HTMLTextAreaElement;
  const { selectionStart, selectionEnd } = el;
  void replaceText(
    props.modelValue.slice(0, selectionStart) +
      "  " +
      props.modelValue.slice(selectionEnd),
    selectionStart + 2,
  );
}

const room = ref<HTMLElement | null>(null);
const frame = ref<HTMLElement | null>(null);
const area = ref<HTMLElement | null>(null);
const below = ref<HTMLElement | null>(null);
/** The code area as drawn, for the drag bar to report and start from. */
const areaHeight = ref(MIN_EDITOR_HEIGHT);
/**
 * What has to stay visible in a low window: the smallest code area with the
 * bars, the notes and the slot around it. The page grows to fit this and never
 * to fit the text, which only CSS containment on the room can leave out.
 */
const roomNeeded = ref(MIN_EDITOR_HEIGHT);
let observer: ResizeObserver | null = null;

function measure(): void {
  if (!frame.value || !area.value || !below.value) return;
  areaHeight.value = area.value.offsetHeight;
  const around = [...frame.value.children, below.value]
    .filter((element) => element !== area.value)
    .reduce((sum, element) => sum + element.getBoundingClientRect().height, 0);
  const borders = frame.value.offsetHeight - frame.value.clientHeight;
  roomNeeded.value = MIN_EDITOR_HEIGHT + around + borders;
}

onMounted(() => {
  measure();
  if (typeof ResizeObserver === "undefined" || !frame.value) return;
  observer = new ResizeObserver(measure);
  for (const element of [...frame.value.children, below.value])
    if (element) observer.observe(element);
});
onBeforeUnmount(() => observer?.disconnect());

function setHeight(px: number): void {
  height.value = clampEditorHeight(px);
}

/** A press on the bar moves a little by accident. Less than this is no drag. */
const DRAG_THRESHOLD = 4;

/** Where the pointer grabbed the drag bar, while it is held. */
let grabbed: { y: number; height: number; moved: boolean } | null = null;
/**
 * The room's height at that moment, kept until the bar is let go. Without it a
 * page scrolled to its end gets shorter with the editor and scrolls back, so
 * the bar stays behind while the pointer moves up.
 */
const heldRoom = ref(0);

function startDrag(event: PointerEvent): void {
  if (event.button !== 0) return;
  measure();
  grabbed = { y: event.clientY, height: areaHeight.value, moved: false };
  heldRoom.value = room.value?.offsetHeight ?? 0;
  // The drag goes on when the pointer leaves the thin bar.
  (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
}

function drag(event: PointerEvent): void {
  if (!grabbed) return;
  const distance = event.clientY - grabbed.y;
  grabbed.moved ||= Math.abs(distance) >= DRAG_THRESHOLD;
  if (grabbed.moved) setHeight(grabbed.height + distance);
}

function endDrag(): void {
  grabbed = null;
  heldRoom.value = 0;
}

const HEIGHT_STEP = 24;

function onBarKey(event: KeyboardEvent): void {
  if (event.key === "ArrowUp") setHeight(areaHeight.value - HEIGHT_STEP);
  else if (event.key === "ArrowDown") setHeight(areaHeight.value + HEIGHT_STEP);
  else if (event.key === "Enter") height.value = null;
  else return;
  event.preventDefault();
}

function focus(): void {
  textarea.value?.focus();
}

/** The line `insertText` writes to, or null before the caret was placed. */
function insertionLine(): number | null {
  const el = textarea.value;
  if (!el || !caretPlaced.value) return null;
  onCaretMove();
  return caretLine.value;
}

/** Puts text at the caret, over any selection, like a paste. */
async function insertText(text: string): Promise<void> {
  const el = textarea.value;
  if (!el || props.disabled) return;
  const { selectionStart, selectionEnd } = el;
  await replaceText(
    props.modelValue.slice(0, selectionStart) +
      text +
      props.modelValue.slice(selectionEnd),
    selectionStart + text.length,
  );
}

defineExpose({ focus, insertionLine, insertText });
</script>

<template>
  <div
    ref="room"
    data-fill-page
    class="flex flex-1 flex-col"
    :class="height === null ? 'contain-size' : ''"
    :style="{
      minHeight: `${height === null ? roomNeeded : heldRoom}px`,
    }">
    <div
      ref="frame"
      data-testid="env-editor"
      class="flex flex-col overflow-x-hidden overflow-y-auto rounded-card border bg-panel transition-colors focus-within:border-accent"
      :class="[
        height === null ? '' : 'shrink-0',
        issues.length > 0 ? 'border-crit/60' : 'border-line',
      ]">
      <!-- Editor tab bar: filename + dirty dot + context, editor chrome. -->
      <div
        class="flex shrink-0 items-center gap-2 border-b border-line-soft bg-panel px-3 py-2">
        <span
          class="flex items-center gap-1.5 font-mono text-xs text-ink-strong">
          <span
            v-if="dirty"
            class="h-2 w-2 rounded-full bg-accent"
            aria-hidden="true"
            data-testid="env-editor-dirty" />
          {{ filename }}
        </span>
        <span v-if="subtitle" class="truncate text-xs text-ink-faint">
          {{ subtitle }}
        </span>
        <button
          type="button"
          :aria-pressed="wrap"
          class="ml-auto shrink-0 cursor-pointer rounded-control px-2 text-xs transition-colors hover:text-ink-strong"
          :class="wrap ? 'bg-raised text-ink-strong' : 'text-ink-muted'"
          data-testid="env-editor-wrap"
          @click="wrap = !wrap">
          Wrap lines
        </button>
        <span class="font-mono text-xs text-ink-faint">dotenv</span>
      </div>

      <!-- Code area: gutter column + tokenized highlight overlay, on the
         darker canvas so the editor reads as a distinct surface. As tall as
         its lines until the frame runs out of room, then it scrolls. Its font
         sets the `ch` that keeps the caret clear of the pinned gutter. -->
      <div
        ref="area"
        class="flex min-h-[12rem] flex-col overflow-auto scroll-pl-[7ch] bg-canvas font-mono text-xs"
        :style="
          height === null ? undefined : { flex: 'none', height: `${height}px` }
        "
        data-testid="env-editor-area">
        <div
          class="relative shrink-0 grow [--code-left:6ch] [--code-right:1ch]"
          :class="wrap ? '' : 'w-max min-w-full'">
          <!-- Highlight overlay: gutter number + tokens per logical line. -->
          <div
            aria-hidden="true"
            class="block w-full py-3 font-mono text-xs leading-relaxed">
            <div
              v-for="(tokens, line) in displayTokens"
              :key="line"
              class="flex">
              <span
                aria-hidden="true"
                class="sticky left-0 z-10 w-[6ch] shrink-0 select-none border-r border-line-soft bg-panel pr-[1ch] text-right"
                :class="
                  errorLines.has(line + 1)
                    ? 'font-semibold text-crit'
                    : line + 1 === caretLine
                      ? 'text-ink-strong'
                      : 'text-ink-faint'
                "
                >{{ line + 1 }}</span
              ><span
                class="min-w-0 flex-1"
                :class="[textLayout, line + 1 === caretLine ? 'bg-raised' : '']"
                ><template v-if="caretLineParts && line + 1 === caretLine"
                  ><span
                    v-for="(token, tokenIndex) in caretLineParts.before"
                    :key="`b${tokenIndex}`"
                    :class="tokenClass[token.type]"
                    >{{ token.text }}</span
                  ><span :ref="setMarker" data-testid="caret-marker" /><span
                    v-for="(token, tokenIndex) in caretLineParts.after"
                    :key="`a${tokenIndex}`"
                    :class="tokenClass[token.type]"
                    >{{ token.text }}</span
                  ></template
                ><template v-else
                  ><template v-if="tokens.length === 0">&#8203;</template
                  ><span
                    v-for="(token, tokenIndex) in tokens"
                    :key="tokenIndex"
                    :class="tokenClass[token.type]"
                    >{{ token.text }}</span
                  ></template
                ></span
              >
            </div>
          </div>
          <!-- Input layer: transparent text, visible caret. -->
          <textarea
            ref="textarea"
            :value="modelValue"
            :disabled="disabled"
            :aria-label="ariaLabel"
            :placeholder="placeholder"
            :aria-invalid="issues.length > 0 ? true : undefined"
            spellcheck="false"
            autocapitalize="off"
            autocomplete="off"
            data-testid="env-editor-input"
            :aria-autocomplete="references ? 'list' : undefined"
            :aria-controls="listOpen ? listId : undefined"
            :aria-activedescendant="
              listOpen ? `${listId}-${active}` : undefined
            "
            class="absolute inset-0 w-full resize-none overflow-hidden bg-transparent py-3 font-mono text-xs leading-relaxed text-transparent caret-accent-strong outline-none selection:bg-accent-soft placeholder:text-ink-faint disabled:opacity-50"
            :class="textLayout"
            :style="{ paddingLeft: `${GUTTER_CH}ch` }"
            @input="onInput"
            @keydown="onKeydown"
            @keyup="placeCaret"
            @click="placeCaret"
            @select="placeCaret"
            @focus="
              caretPlaced = true;
              onFocus();
            "
            @blur="onBlur" />
          <Teleport to="body">
            <div
              v-if="listOpen"
              ref="popup"
              class="fixed z-[55] w-80 max-w-[calc(100vw-1rem)]"
              :style="popupStyle">
              <ReferenceSuggestions
                :id="listId"
                :keys="suggestions"
                :active="active"
                :environment-name="environmentName"
                @hover="active = $event"
                @pick="pick" />
            </div>
          </Teleport>
        </div>
      </div>

      <!-- The invisible `before` makes it 24px tall for a finger. It reaches
           down, so the last line of text keeps its taps. -->
      <div
        role="separator"
        aria-orientation="horizontal"
        aria-label="Editor height"
        :aria-valuenow="areaHeight"
        :aria-valuemin="MIN_EDITOR_HEIGHT"
        :aria-valuemax="MAX_EDITOR_HEIGHT"
        :aria-valuetext="height === null ? 'Fits the text' : `${height} pixels`"
        tabindex="0"
        title="Drag to change the height. Double-click to fit the text."
        class="group relative flex h-2.5 shrink-0 cursor-row-resize before:absolute before:inset-x-0 before:top-0 before:h-6 touch-none items-center justify-center border-t border-line-soft bg-panel outline-none focus-visible:bg-raised"
        data-testid="env-editor-resize"
        @pointerdown="startDrag"
        @pointermove="drag"
        @lostpointercapture="endDrag"
        @dblclick="height = null"
        @keydown="onBarKey">
        <span
          class="h-0.5 w-8 rounded-full bg-line-strong transition-colors group-hover:bg-ink-faint group-focus-visible:bg-accent" />
      </div>

      <!-- Status bar: cursor position and counts — the editor's heartbeat. -->
      <div
        class="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-0.5 border-t border-line-soft bg-panel px-3 py-1.5 font-mono text-xs text-ink-faint">
        <span>Ln {{ caretLine }}, Col {{ caretCol }}</span>
        <span>{{ keyCount }} keys</span>
        <span :class="issues.length > 0 ? 'text-crit' : ''">
          {{ issues.length }} problems
        </span>
        <span class="ml-auto hidden sm:inline">ENV · UTF-8</span>
      </div>

      <!-- Names that match no key: a note, never a problem. -->
      <DbExpand class="shrink-0">
        <div
          v-if="unknownNames.length > 0"
          data-testid="env-editor-reference-hints"
          class="flex flex-col gap-1 border-t border-line-soft bg-panel px-3 py-2">
          <p
            v-for="hint in unknownNames"
            :key="`${hint.line}-${hint.name}`"
            class="font-mono text-xs text-ink-muted">
            Line {{ hint.line }}: no secret named {{ hint.name }} in
            {{ environmentName }}. It is delivered as text until one exists.
            <button
              v-if="hint.closest"
              type="button"
              :disabled="disabled"
              class="cursor-pointer text-accent-strong underline underline-offset-2 disabled:cursor-default disabled:opacity-50"
              @click="useKey(hint.name, hint.closest)">
              Use {{ hint.closest }}
            </button>
          </p>
        </div>
      </DbExpand>

      <!-- Problems strip -->
      <DbExpand class="shrink-0">
        <div
          v-if="issues.length > 0"
          data-testid="env-editor-issues"
          class="flex flex-col gap-1 border-t border-crit/30 bg-crit/5 px-3 py-2">
          <p
            v-for="issue in visibleIssues"
            :key="`${issue.line}-${issue.message}`"
            class="font-mono text-xs text-crit">
            Line {{ issue.line }}: {{ issue.message }}
          </p>
          <p v-if="hiddenIssueCount > 0" class="font-mono text-xs text-crit/80">
            +{{ hiddenIssueCount }} more issue(s)…
          </p>
        </div>
      </DbExpand>
    </div>
    <div ref="below" class="shrink-0">
      <slot />
    </div>
  </div>
</template>
