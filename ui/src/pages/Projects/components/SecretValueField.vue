<script setup lang="ts">
import { computed, ref, useId } from "vue";
import ReferenceSuggestions from "./ReferenceSuggestions.vue";
import { useKeySuggestions } from "~/composable/key-suggestions";
import {
  closestKey,
  referenceSegments,
  splitSegmentsAt,
  unknownReferences,
} from "~/utils/secret-references";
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
const textarea = ref<HTMLTextAreaElement | null>(null);
const marker = ref<HTMLElement | null>(null);
const popup = ref<HTMLElement | null>(null);

const keySet = computed(() => new Set(props.keys));
const segments = computed(() =>
  referenceSegments(props.modelValue, keySet.value),
);
const unknown = computed(() =>
  unknownReferences(props.modelValue, keySet.value)
    .slice(0, 3)
    .map((name) => ({ name, closest: closestKey(name, props.keys) })),
);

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
} = useKeySuggestions({
  textarea,
  marker,
  popup,
  text: () => props.modelValue,
  keys: () => props.keys,
  change: (text) => emit("update:modelValue", text),
});

const split = computed(() =>
  listOpen.value ? splitSegmentsAt(segments.value, caret.value) : null,
);

function onKeydown(event: KeyboardEvent): void {
  // Escape closes the list, not the dialog around it.
  if (onListKey(event) && event.key === "Escape") event.stopPropagation();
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
            :aria-controls="listOpen ? listId : undefined"
            :aria-activedescendant="
              listOpen ? `${listId}-${active}` : undefined
            "
            class="value-text code-wrap absolute inset-0 h-full w-full resize-none overflow-hidden bg-transparent pb-2.5 pl-3.5 pt-1 font-mono text-base leading-relaxed text-transparent caret-ink-strong outline-none selection:bg-accent-soft placeholder:text-ink-faint disabled:cursor-default sm:text-xs"
            @input="onInput"
            @keydown="onKeydown"
            @keyup="onCaretMove"
            @click="onCaretMove"
            @select="onCaretMove"
            @focus="onFocus"
            @blur="onBlur" />
        </div>
      </div>
    </div>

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
