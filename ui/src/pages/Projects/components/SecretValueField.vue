<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from "vue";
import ReferenceSuggestions from "./ReferenceSuggestions.vue";
import { useAnchoredPopup } from "~/composable/anchored-popup";
import {
  closestKey,
  insertReference,
  openReferenceAt,
  referenceSegments,
  renameReference,
  splitSegmentsAt,
  suggestKeys,
  unknownReferences,
} from "~/utils/secret-references";
import { isComposing, isUndoOrRedo, typeText } from "~/utils/type-text";
import { DbExpand } from "~/components/ui";

/**
 * SecretValueField — the Value box of Add secret and Edit value while the
 * server fills in secret references. It looks like `DbTextarea`, and adds:
 * `${KEY}` coloured when it will be filled in, the keys of this environment
 * offered after `${`, and a note for a `${NAME}` that matches no secret.
 * The note never blocks saving: the name may be meant for a shell.
 *
 * A transparent textarea sits over a coloured copy of its text, the way
 * `EnvFileEditor` does it. Both share the same font, size and padding, so
 * `code-wrap` makes them wrap the same. Presentation-only: the parent owns the value.
 */
const props = withDefaults(
  defineProps<{
    modelValue: string;
    /** Keys a reference can name: this environment's text secrets. */
    keys: readonly string[];
    environmentName: string;
    label?: string;
    name?: string;
    placeholder?: string;
    hint?: string | null;
    disabled?: boolean;
    required?: boolean;
  }>(),
  {
    label: "Value",
    name: undefined,
    placeholder: undefined,
    hint: undefined,
  },
);

const emit = defineEmits<{ "update:modelValue": [value: string] }>();

const id = useId();
const listId = `${id}-suggestions`;
const textarea = ref<HTMLTextAreaElement | null>(null);

const keySet = computed(() => new Set(props.keys));
const segments = computed(() =>
  referenceSegments(props.modelValue, keySet.value),
);
const unknown = computed(() =>
  unknownReferences(props.modelValue, keySet.value)
    .slice(0, 3)
    .map((name) => ({ name, closest: closestKey(name, props.keys) })),
);

/* Suggestions open from typing. Escape or moving the caret closes them, so
   the arrow keys and Enter work normally inside a finished `${KEY}`. */
const caret = ref(0);
const focused = ref(false);
const typing = ref(false);
const active = ref(0);

const open = computed(() => {
  if (!focused.value || !typing.value) return null;
  return openReferenceAt(props.modelValue, caret.value);
});
const suggestions = computed(() =>
  open.value ? suggestKeys(open.value.typed, props.keys) : [],
);
const showList = computed(() => suggestions.value.length > 0);

/* The list floats at the caret: a marker sits there in the coloured copy. */
const marker = ref<HTMLElement | null>(null);
const popup = ref<HTMLElement | null>(null);
const { style: popupStyle, place } = useAnchoredPopup(marker, popup, showList);
const split = computed(() =>
  showList.value ? splitSegmentsAt(segments.value, caret.value) : null,
);
watch([showList, caret, () => props.modelValue], () => place(), {
  flush: "post",
});

function track(): void {
  const el = textarea.value;
  if (!el) return;
  // The keyup and select events that follow typing report the same caret.
  if (el.selectionStart !== caret.value || el.selectionEnd !== caret.value)
    typing.value = false;
  caret.value = el.selectionStart;
  if (active.value >= suggestions.value.length) active.value = 0;
}

function onBlur(): void {
  focused.value = false;
  typing.value = false;
}

function onInput(event: Event): void {
  const el = event.target as HTMLTextAreaElement;
  typing.value = !isUndoOrRedo(event);
  active.value = 0;
  emit("update:modelValue", el.value);
  caret.value = el.selectionStart;
}

async function setText(text: string, at: number): Promise<void> {
  const el = textarea.value;
  if (!el) return;
  if (!typeText(el, text)) {
    emit("update:modelValue", text);
    await nextTick();
  }
  el.focus();
  el.setSelectionRange(at, at);
  caret.value = at;
  typing.value = false;
}

function pick(key: string): void {
  const reference = open.value;
  if (!reference) return;
  const next = insertReference(
    props.modelValue,
    caret.value,
    reference.from,
    key,
  );
  active.value = 0;
  void setText(next.text, next.caret);
}

function onKeydown(event: KeyboardEvent): void {
  if (!showList.value || isComposing(event)) return;
  const count = suggestions.value.length;
  if (event.key === "ArrowDown") {
    event.preventDefault();
    active.value = (active.value + 1) % count;
  } else if (event.key === "ArrowUp") {
    event.preventDefault();
    active.value = (active.value - 1 + count) % count;
  } else if (event.key === "Enter" || event.key === "Tab") {
    event.preventDefault();
    const key = suggestions.value[active.value];
    if (key) pick(key);
  } else if (event.key === "Escape") {
    // Closes the list, not the dialog around it.
    event.preventDefault();
    event.stopPropagation();
    typing.value = false;
  }
}

function useKey(from: string, to: string): void {
  const at = textarea.value?.selectionStart ?? props.modelValue.length;
  const next = renameReference(props.modelValue, from, to, at);
  void setText(next.text, next.caret);
}
</script>

<template>
  <div class="flex flex-col gap-1.5" data-testid="secret-value-field">
    <div
      class="rounded-control bg-raised transition-colors duration-150 focus-within:bg-line"
      :class="disabled ? 'opacity-50' : ''">
      <label
        :for="id"
        class="block px-3.5 pb-0.5 pt-2 text-xs font-semibold text-ink-muted">
        {{ label
        }}<span v-if="required" class="ml-0.5 text-crit" aria-hidden="true"
          >*</span
        >
      </label>
      <div class="max-h-72 overflow-y-auto">
        <div class="relative">
          <!-- The coloured copy. It sets the height; the textarea covers it. -->
          <div
            aria-hidden="true"
            class="value-text code-wrap min-h-[7.25rem] whitespace-pre-wrap break-words pb-2.5 pl-3.5 pt-1 font-mono text-base leading-relaxed text-ink-strong sm:text-xs"
            data-testid="secret-value-overlay">
            <template v-if="split"
              ><span
                v-for="(segment, index) in split.before"
                :key="`b${index}`"
                :class="
                  segment.kind === 'reference'
                    ? 'text-accent-strong'
                    : 'text-ink-strong'
                "
                >{{ segment.text }}</span
              ><span ref="marker" data-testid="caret-marker" /><span
                v-for="(segment, index) in split.after"
                :key="`a${index}`"
                :class="
                  segment.kind === 'reference'
                    ? 'text-accent-strong'
                    : 'text-ink-strong'
                "
                >{{ segment.text }}</span
              ></template
            ><template v-else
              ><span
                v-for="(segment, index) in segments"
                :key="index"
                :class="
                  segment.kind === 'reference'
                    ? 'text-accent-strong'
                    : 'text-ink-strong'
                "
                :data-reference="segment.kind === 'reference' || undefined"
                >{{ segment.text }}</span
              ></template
            >&#8203;
          </div>
          <textarea
            :id="id"
            ref="textarea"
            :name="name"
            :value="modelValue"
            :placeholder="placeholder"
            :disabled="disabled"
            :required="required"
            spellcheck="false"
            autocapitalize="off"
            autocomplete="off"
            aria-autocomplete="list"
            :aria-controls="showList ? listId : undefined"
            :aria-activedescendant="
              showList ? `${listId}-${active}` : undefined
            "
            class="value-text code-wrap absolute inset-0 h-full w-full resize-none overflow-hidden bg-transparent pb-2.5 pl-3.5 pt-1 font-mono text-base leading-relaxed text-transparent caret-ink-strong outline-none selection:bg-accent-soft placeholder:text-ink-faint disabled:cursor-default sm:text-xs"
            @input="onInput"
            @keydown="onKeydown"
            @keyup="track"
            @click="track"
            @select="track"
            @focus="
              focused = true;
              track();
            "
            @blur="onBlur" />
        </div>
      </div>
    </div>

    <Teleport to="body">
      <div
        v-if="showList"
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

    <DbExpand gap="0.375rem">
      <div class="flex flex-col gap-1.5">
        <template v-if="unknown.length > 0">
          <p
            v-for="entry in unknown"
            :key="entry.name"
            class="text-xs text-ink-muted"
            data-testid="reference-hint">
            No secret named <span class="font-mono">{{ entry.name }}</span> in
            <span class="font-mono">{{ environmentName }}</span
            >. It is delivered as text until one exists.
            <button
              v-if="entry.closest"
              type="button"
              :disabled="disabled"
              class="cursor-pointer text-accent-strong underline underline-offset-2 disabled:cursor-default disabled:opacity-50"
              @click="useKey(entry.name, entry.closest)">
              Use {{ entry.closest }}
            </button>
          </p>
        </template>
        <p v-else-if="hint" class="text-xs text-ink-muted">
          {{ hint }}
          <template v-if="keys.length > 0">
            Type <span class="font-mono">${</span> to use another secret.
            <span class="font-mono">${PORT:-5432}</span> gives 5432 when PORT is
            missing or empty.
          </template>
        </p>
      </div>
    </DbExpand>
  </div>
</template>

<style scoped>
.value-text {
  font-variant-ligatures: none;
  --code-left: 0.875rem;
  --code-right: 0.875rem;
}
</style>
