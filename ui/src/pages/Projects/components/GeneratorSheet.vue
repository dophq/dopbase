<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { CheckIcon, CopyIcon, RefreshIcon } from "~/assets/icons";
import {
  DbAlert,
  DbButton,
  DbCheckbox,
  DbExpand,
  DbInput,
  DbSelect,
  DbSheet,
} from "~/components/ui";
import { NARROW_SCREEN, useMediaQuery } from "~/composable";
import { copyText } from "~/utils/clipboard";
import {
  generatePassword,
  generateValue,
  opensslCommand,
  PASSWORD_LENGTH,
  PASSWORD_SYMBOLS,
} from "~/utils/generate-value";
import { SECRET_KINDS } from "~/utils/secret-kinds";

/**
 * GeneratorSheet — makes a random value in the browser for the `.env`
 * editor. The value lives here only while the sheet is open. The kind,
 * length and symbols stay for the next time.
 */
const props = defineProps<{
  open: boolean;
  /** The line Insert puts the value on, or null when no line was picked. */
  line: number | null;
}>();

const emit = defineEmits<{ insert: [value: string]; close: [] }>();

const PASSWORD = "password";
const kindOptions = [
  { value: PASSWORD, label: "Password · you choose the length" },
  ...SECRET_KINDS.map((kind) => ({ value: kind.id, label: kind.label })),
];

const narrow = useMediaQuery(NARROW_SCREEN);

const kind = ref(PASSWORD);
const length = ref(String(PASSWORD_LENGTH.default));
const symbols = ref(true);
const value = ref("");
const copied = ref(false);
const copyBlocked = ref(false);

/** The key kind picked, or null for a password. */
const keyKind = computed(
  () => SECRET_KINDS.find((option) => option.id === kind.value) ?? null,
);
const about = computed(
  () =>
    keyKind.value?.about ??
    "For database users, admin accounts and anything a person may have to type.",
);
const openssl = computed(
  () => keyKind.value && opensslCommand(keyKind.value.generate),
);
const lengthError = computed(() => {
  const count = Number(length.value);
  return Number.isInteger(count) &&
    count >= PASSWORD_LENGTH.min &&
    count <= PASSWORD_LENGTH.max
    ? null
    : `Choose ${PASSWORD_LENGTH.min} to ${PASSWORD_LENGTH.max} characters.`;
});

function regenerate(): void {
  copied.value = false;
  copyBlocked.value = false;
  if (!props.open) value.value = "";
  else if (keyKind.value) value.value = generateValue(keyKind.value.generate);
  else
    value.value = lengthError.value
      ? ""
      : generatePassword(Number(length.value), symbols.value);
}
watch([() => props.open, kind, length, symbols], regenerate, {
  immediate: true,
});

async function copy(): Promise<void> {
  const text = value.value;
  const worked = await copyText(text);
  if (value.value !== text) return;
  copied.value = worked;
  copyBlocked.value = !worked;
}
</script>

<template>
  <DbSheet
    :open="open"
    title="Generate a value"
    :side="narrow ? 'bottom' : 'right'"
    @close="emit('close')">
    <div
      class="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-5 py-5"
      data-testid="generator">
      <div class="flex flex-col gap-1.5">
        <div
          class="flex min-h-13 items-center gap-2 rounded-control border border-line bg-canvas py-2 pl-3.5 pr-2">
          <span
            class="min-w-0 flex-1 select-all break-all font-mono text-xs leading-relaxed text-ink-strong"
            data-testid="generator-value"
            >{{ value }}</span
          >
          <button
            type="button"
            class="flex h-9 w-9 shrink-0 cursor-pointer items-center justify-center rounded-control text-ink-muted transition-colors hover:bg-raised hover:text-ink-strong disabled:cursor-default disabled:opacity-50"
            aria-label="New value"
            title="New value"
            :disabled="!value"
            data-testid="generator-refresh"
            @click="regenerate">
            <RefreshIcon class="h-4 w-4" />
          </button>
        </div>
        <p class="min-h-4 text-xs text-ink-muted">
          <template v-if="value">
            {{ value.length }} characters. Not saved until you save the editor.
          </template>
        </p>
        <p v-if="openssl" class="text-xs text-ink-muted">
          Same as <code class="font-mono text-ink">{{ openssl }}</code>
        </p>
      </div>

      <div class="flex flex-col gap-1.5">
        <DbSelect v-model="kind" label="Kind" :options="kindOptions" />
        <p class="text-xs text-ink-muted">{{ about }}</p>
      </div>

      <template v-if="!keyKind">
        <DbInput
          v-model="length"
          type="number"
          label="Length"
          :min="PASSWORD_LENGTH.min"
          :max="PASSWORD_LENGTH.max"
          :error="lengthError"
          :hint="`${PASSWORD_LENGTH.min} to ${PASSWORD_LENGTH.max} characters.`" />
        <div class="flex flex-col gap-1.5">
          <DbCheckbox v-model="symbols" label="Include symbols" />
          <p class="text-xs text-ink-muted">
            Adds
            <span class="font-mono">{{ [...PASSWORD_SYMBOLS].join(" ") }}</span
            >. They work unquoted in a .env line and in a connection URL.
          </p>
        </div>
      </template>
    </div>

    <div
      class="flex shrink-0 flex-col border-t border-line-soft px-5 py-3.5"
      data-testid="generator-actions">
      <DbExpand gap="0.75rem">
        <DbAlert v-if="copyBlocked" data-testid="generator-copy-blocked">
          The browser blocked the copy. Select the value and copy it by hand.
        </DbAlert>
        <p v-else-if="line === null" class="text-xs text-ink-muted">
          Click a line in the editor first.
        </p>
      </DbExpand>
      <div class="flex justify-end gap-2">
        <DbButton
          class="max-sm:flex-1"
          :disabled="!value"
          data-testid="generator-copy"
          @click="copy">
          <CheckIcon v-if="copied" class="h-4 w-4 text-ok" />
          <CopyIcon v-else class="h-4 w-4" />
          <span aria-live="polite">{{ copied ? "Copied" : "Copy" }}</span>
        </DbButton>
        <DbButton
          variant="primary"
          class="max-sm:flex-1"
          :disabled="!value || line === null"
          data-testid="generator-insert"
          @click="emit('insert', value)">
          {{ line === null ? "Insert" : `Insert at line ${line}` }}
        </DbButton>
      </div>
    </div>
  </DbSheet>
</template>
