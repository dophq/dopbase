<script setup lang="ts">
import { computed, nextTick, ref } from "vue";
import SecretFileDrop from "./SecretFileDrop.vue";
import SecretValueField from "./SecretValueField.vue";
import {
  DbAlert,
  DbExpand,
  DbRadioCard,
  DbSegment,
  DbSelect,
  DbTextarea,
} from "~/components/ui";
import type { SecretFileDraft, SecretValueKind } from "~/utils/file-secret";
import { SECRET_KINDS, secretKind } from "~/utils/secret-kinds";

/**
 * SecretFileField — the Value area of Add secret and Edit value. Choose
 * Text to type or paste a value, or to have the server generate one, or
 * File to upload one. A file dropped on the text box switches to File and
 * takes it. Owns no form state: the parent holds the kind, the typed value,
 * the generated kind and the file, and saves the one the choice names.
 */
const props = defineProps<{
  kind: SecretValueKind;
  /** Under Text: type or paste the value, or have the server generate it. */
  textSource: "type" | "generate";
  /** The id of the kind to generate, from SECRET_KINDS. */
  generateKind: string;
  /** The typed value. Kept, but not saved, while File is chosen. */
  modelValue: string;
  file: SecretFileDraft | null;
  /** Disables typing, for a secret saved with an empty value. */
  disabled?: boolean;
  required?: boolean;
  hint?: string | null;
  /**
   * Keys a `${KEY}` reference can name, while the server has secret
   * references on. Null keeps the plain text box.
   */
  referenceKeys?: readonly string[] | null;
  environmentName?: string;
}>();

const emit = defineEmits<{
  "update:kind": [kind: SecretValueKind];
  "update:modelValue": [value: string];
  "update:file": [file: SecretFileDraft | null];
  "update:textSource": [source: "type" | "generate"];
  "update:generateKind": [id: string];
}>();

const sourceOptions = [
  { value: "type", label: "Type or paste" },
  { value: "generate", label: "Generate" },
] as const;

const kindOptions = SECRET_KINDS.map((kind) => ({
  value: kind.id,
  label: kind.label,
}));

const generateHint = computed(() => secretKind(props.generateKind).hint);

function onSource(value: string): void {
  emit("update:textSource", value === "generate" ? "generate" : "type");
}

const drop = ref<InstanceType<typeof SecretFileDrop> | null>(null);

async function onTextDrop(event: DragEvent): Promise<void> {
  const files = event.dataTransfer?.files;
  if (!files || files.length === 0) return;
  emit("update:kind", "file");
  // The upload box mounts once the parent has switched to File.
  await nextTick();
  await drop.value?.take(files);
}
</script>

<template>
  <div class="flex flex-col gap-3" data-testid="secret-file-field">
    <div
      class="grid gap-2 sm:grid-cols-2"
      role="radiogroup"
      aria-label="Text or file">
      <DbRadioCard
        name="secret-value-kind"
        value="text"
        :checked="kind === 'text'"
        label="Text"
        description="Type or paste the value."
        @select="emit('update:kind', 'text')" />
      <DbRadioCard
        name="secret-value-kind"
        value="file"
        :checked="kind === 'file'"
        label="File"
        description="Upload a key, certificate or keystore."
        @select="emit('update:kind', 'file')" />
    </div>
    <DbExpand gap="0.75rem">
      <div v-if="kind === 'file'" class="flex flex-col gap-1.5">
        <SecretFileDrop
          ref="drop"
          :file="file"
          @update:file="emit('update:file', $event)" />
        <p v-if="hint" class="text-xs text-ink-muted">{{ hint }}</p>
      </div>
      <div v-else class="flex flex-col gap-3">
        <DbSegment
          :model-value="textSource"
          :options="sourceOptions"
          label="Type or generate the value"
          class="self-start"
          @update:model-value="onSource" />
        <div
          v-if="textSource === 'generate'"
          class="flex flex-col gap-3"
          data-testid="secret-generate">
          <div class="flex flex-col gap-1.5">
            <DbSelect
              :model-value="generateKind"
              label="Kind"
              :options="kindOptions"
              @update:model-value="emit('update:generateKind', $event)" />
            <p class="text-xs text-ink-muted">
              {{ generateHint }} Made on the server when you save; reveal it to
              copy.
            </p>
          </div>
          <DbAlert tone="info">
            Good for secrets your app makes up itself: session and JWT secrets,
            API tokens, database passwords, webhook signing secrets and
            encryption keys. Paste a key another service gives you instead.
          </DbAlert>
        </div>
        <div v-else @dragover.prevent @drop.prevent="onTextDrop">
          <SecretValueField
            v-if="referenceKeys"
            :model-value="modelValue"
            :keys="referenceKeys"
            :environment-name="environmentName ?? ''"
            name="value"
            :disabled="disabled"
            :required="required"
            placeholder="paste the secret value"
            :hint="hint"
            @update:model-value="emit('update:modelValue', $event)" />
          <DbTextarea
            v-else
            :model-value="modelValue"
            label="Value"
            name="value"
            :rows="5"
            :disabled="disabled"
            :required="required"
            placeholder="paste the secret value"
            :hint="hint"
            @update:model-value="emit('update:modelValue', $event)" />
        </div>
      </div>
    </DbExpand>
  </div>
</template>
