<script setup lang="ts">
import { computed, nextTick, ref, toRef, watch } from "vue";
import { useRoute, useRouter } from "vue-router";
import { useSecretsPanelController } from "./SecretsPanel.controller";
import { COPY_BLOCKED } from "./SecretKeySelection.controller";
import { useImportSecretsDialogController } from "./ImportSecretsDialog.controller";
import EnvFileEditor from "./EnvFileEditor.vue";
import EnvFileEditorSkeleton from "./EnvFileEditorSkeleton.vue";
import GeneratorSheet from "./GeneratorSheet.vue";
import FirstRunChecklist from "./FirstRunChecklist.vue";
import EmptyEnvironmentStart from "./EmptyEnvironmentStart.vue";
import CopySecretsDialog from "./CopySecretsDialog.vue";
import {
  useEmptyEnvironmentController,
  type CopySource,
} from "./EmptyEnvironment.controller";
import ImportSecretsDialog from "./ImportSecretsDialog.vue";
import ExportSecretsDialog from "./ExportSecretsDialog.vue";
import SecretHistoryDialog from "./SecretHistoryDialog.vue";
import SecretFormDialog, {
  type SecretFormTarget,
} from "./SecretFormDialog.vue";
import SecretsTable from "./SecretsTable.vue";
import {
  DbAlert,
  DbBadge,
  DbButton,
  DbConfirmDialog,
  DbExpand,
  DbSearchField,
  DbSegment,
  DbSkeleton,
} from "~/components/ui";
import {
  DownloadIcon,
  KeyIcon,
  PlusIcon,
  ShieldIcon,
  UploadIcon,
} from "~/assets/icons";
import { formatList } from "~/utils/format";
import { reaches } from "~/services/access.api";
import { useAuthStore } from "~/stores/auth.store";
import type { Level } from "~/services/access.api";
import type { SecretMetadata } from "~/services";

/**
 * SecretsPanel — the secrets of one environment, as a table or a `.env`
 * editor, with the dialogs that act on them.
 *
 * Metadata only: values are fetched exclusively via the reveal flow with
 * its 30-second auto-hide, or submitted through the create/edit dialog and
 * immediately discarded. Values are never rendered in listings.
 *
 * The Editor view is the exception: it is a reauth-gated, in-memory
 * editing buffer (see the controller) wiped on close, environment change,
 * and unmount.
 */
const props = defineProps<{
  environmentId: string;
  environmentName: string;
  projectName: string;
  /** Every environment in the project, for the first-run checklist. */
  environmentNames: string[];
  /** Your level here. Without one, every action shows. */
  level?: Level;
  /** Whether you can open the project's Access tab. */
  canOpenAccess?: boolean;
}>();

// The server checks every action; this only hides what would be refused.
const canRead = computed(() => !props.level || reaches(props.level, "read"));
const canWrite = computed(() => !props.level || reaches(props.level, "write"));

const environmentIdRef = computed(() => props.environmentId);
const controller = useSecretsPanelController(environmentIdRef);
// Files dropped on the first-run checklist go through the same parsing and
// review page as the Import dialog.
const dropImport = useImportSecretsDialogController(
  environmentIdRef,
  toRef(props, "environmentName"),
  ref(false),
);
const route = useRoute();
const router = useRouter();
// Returning from the full-page import sets an `imported` timestamp in the
// query. Refetch so the table reflects what was just applied.
watch(
  () => route.query.imported,
  () => {
    if (route.name === "environment") void controller.reload();
  },
);
// Destructure so refs auto-unwrap in the template.
const {
  secrets,
  filter,
  visibleSecrets,
  copiedKey,
  loading,
  loadError,
  actionError,
  revealedKey,
  revealingKey,
  revealedValue,
  revealedFile,
  revealCountdown,
  showReferences,
  revealedResolved,
  resolvingReferences,
  hideRevealed,
  reveal,
  editorHiddenFiles,
  editorContent,
  editorLoading,
  editorLoadError,
  editorAwaitingReauth,
  editorSaving,
  editorError,
  editorDiff,
  editorIssues,
  editorDirty,
  editorCanSave,
  openEditor,
  closeEditor,
  saveDraft,
  applyDraft,
  discardDraft,
  backToEditing,
} = controller;

// A copy that works clears the note about an earlier one the browser blocked.
function onKeyNamesCopied(): void {
  if (actionError.value === COPY_BLOCKED) actionError.value = null;
}

type PanelView = "table" | "editor";

/** The key whose version history is open, if any. */
const historyKey = ref<string | null>(null);

function openHistory(key: string): void {
  formTarget.value = null;
  historyKey.value = key;
}

function onRolledBack(): void {
  hideRevealed();
  void controller.reload();
}

const view = ref<PanelView>("table");

const auth = useAuthStore();

/** Editor needs write access and the server's `secret_editor` feature. */
const editorAvailable = computed(() => canWrite.value && auth.secretEditor);

const viewOptions = computed(() =>
  editorAvailable.value
    ? [
        { value: "table", label: "Table" },
        { value: "editor", label: "Editor" },
      ]
    : [{ value: "table", label: "Table" }],
);

/**
 * An empty environment walks writers through their first secrets: the
 * first-run checklist in a new project, or the start panel when another
 * environment already has secrets to copy.
 */
const showChecklist = computed(
  () =>
    view.value === "table" &&
    canWrite.value &&
    secrets.value !== null &&
    secrets.value.length === 0 &&
    !loading.value,
);
const { sources: copySources, view: emptyView } = useEmptyEnvironmentController(
  environmentIdRef,
  toRef(props, "projectName"),
  showChecklist,
);

/** The source and choice the Copy dialog opened with. */
const copyRequest = ref<{ source: CopySource; values: boolean } | null>(null);

function onCopied(): void {
  copyRequest.value = null;
  void controller.reload();
}

function openProjectAccess(): void {
  void router.push({
    name: "project-access",
    params: { projectRef: props.projectName },
  });
}

/** Pending view switch while an unsaved-editor discard is confirmed. */
const discardTarget = ref<PanelView | null>(null);

// The controller wipes the editor buffer when the environment changes, so
// the Editor view would have nothing to show. Every environment opens in
// Table.
watch(environmentIdRef, () => {
  view.value = "table";
  discardTarget.value = null;
  showGenerator.value = false;
});

function switchView(next: PanelView): void {
  if (next === view.value) return;
  if (next === "editor" && !editorAvailable.value) return;
  if (view.value === "editor" && editorDirty.value) {
    discardTarget.value = next;
    return;
  }
  commitSwitch(next);
}

function commitSwitch(next: PanelView): void {
  view.value = next;
  if (next === "editor") void openEditor();
  else closeEditor();
}

function confirmDiscardSwitch(): void {
  const next = discardTarget.value;
  discardTarget.value = null;
  if (next !== null) commitSwitch(next);
}

const editor = ref<InstanceType<typeof EnvFileEditor> | null>(null);
const showGenerator = ref(false);
/** The editor line the generated value goes on, read when the sheet opens. */
const generatorLine = ref<number | null>(null);

function openGenerator(): void {
  generatorLine.value = editor.value?.insertionLine() ?? null;
  showGenerator.value = true;
}

function insertGenerated(value: string): void {
  showGenerator.value = false;
  void editor.value?.insertText(value);
}

const summary = ref<HTMLElement | null>(null);

// The summary opens above the editor, which can be scrolled out of view.
watch(
  editorDiff,
  (diff, before) => {
    if (!diff || before) return;
    summary.value?.focus({ preventScroll: true });
    summary.value?.scrollIntoView({ block: "nearest" });
  },
  { flush: "post" },
);

/** Only this button gives the text its focus back. Typing closes the summary too. */
async function returnToText(): Promise<void> {
  backToEditing();
  await nextTick();
  editor.value?.focus();
}

const diffGroups = computed(() => {
  const diff = editorDiff.value;
  if (!diff) return [];
  return [
    { label: "Added", keys: diff.addedKeys },
    { label: "Updated", keys: diff.updatedKeys },
    { label: "Unchanged", keys: diff.unchangedKeys },
    { label: "Deleted", keys: diff.deletedKeys },
  ].filter((group) => group.keys.length > 0);
});

/* Editor-diff styling: each group reads like a diff hunk. */
const diffGroupClasses: Record<string, string> = {
  Added: "border-ok/30 bg-ok/10",
  Updated: "border-warn/30 bg-warn/10",
  Deleted: "border-crit/30 bg-crit/10",
  Unchanged: "border-line-soft bg-canvas",
};
const diffGroupLabelClasses: Record<string, string> = {
  Added: "text-ok",
  Updated: "text-warn",
  Deleted: "text-crit",
  Unchanged: "text-ink-faint",
};

/** What the add/edit dialog is open for, if anything. */
const formTarget = ref<SecretFormTarget | null>(null);
const deleteTarget = ref<SecretMetadata | null>(null);
const deleteLoading = ref(false);
const deleteError = ref<string | null>(null);
const showImport = ref(false);
const showExport = ref(false);

function openCreate(): void {
  formTarget.value = { mode: "create" };
}

function openEdit(secret: SecretMetadata): void {
  hideRevealed();
  formTarget.value = { mode: "edit", secret };
}

/** How many file secret names the Editor view spells out before counting. */
const NAMED_HIDDEN_FILES = 3;

/** Which file secrets the Editor view leaves out, or null when there are none. */
const hiddenFilesNote = computed(() => {
  const keys = editorHiddenFiles.value;
  if (keys.length === 0) return null;
  if (keys.length === 1)
    return `${keys[0]} is left out and stays as it is when you save.`;
  const named =
    keys.length > NAMED_HIDDEN_FILES
      ? [
          ...keys.slice(0, NAMED_HIDDEN_FILES),
          `${keys.length - NAMED_HIDDEN_FILES} more`,
        ]
      : keys;
  return `${formatList(named)} are left out and stay as they are when you save.`;
});

/** Text secrets a `${KEY}` reference can name, while references are on. */
const referenceKeys = computed<string[] | null>(() => {
  if (!auth.secretReferences) return null;
  return (secrets.value ?? [])
    .filter((secret) => !secret.file)
    .map((secret) => secret.key);
});
const referenceKeySet = computed(() =>
  referenceKeys.value ? new Set(referenceKeys.value) : null,
);
async function confirmDelete(): Promise<void> {
  if (!deleteTarget.value) return;
  deleteLoading.value = true;
  deleteError.value = null;
  try {
    await controller.deleteSecret(deleteTarget.value.key);
    deleteTarget.value = null;
  } catch {
    deleteError.value = "The secret could not be deleted.";
  } finally {
    deleteLoading.value = false;
  }
}
</script>

<template>
  <div class="flex flex-1 flex-col gap-4">
    <!-- Sized by its own width, not the window's: the sidebar takes part of
         the window on desktop. Too narrow for one row, the filter or status
         keeps the switch beside it and the actions take the second row. -->
    <div v-if="!showChecklist" class="@container" data-testid="secrets-toolbar">
      <div class="flex flex-wrap items-center gap-2">
        <div
          class="flex min-w-0 flex-1 items-center"
          :class="view === 'table' ? '@3xl:mr-auto @3xl:flex-none' : ''">
          <DbSearchField
            v-if="view === 'table'"
            v-model="filter"
            class="w-full @3xl:w-55"
            placeholder="Filter keys" />
          <template v-else>
            <DbBadge v-if="editorDirty" tone="warn">unsaved changes</DbBadge>
            <DbBadge v-else-if="editorContent !== null" tone="ok">
              saved
            </DbBadge>
          </template>
        </div>
        <!-- With only the table to show, there is nothing to switch. -->
        <DbSegment
          v-if="viewOptions.length > 1"
          :model-value="view"
          :options="viewOptions"
          label="Show secrets as"
          @update:model-value="switchView($event as PanelView)" />
        <div
          v-if="view === 'table'"
          v-show="canRead || canWrite"
          class="flex w-full justify-end gap-2 @3xl:w-auto">
          <DbButton
            v-if="canRead"
            variant="ghost"
            class="whitespace-nowrap @max-md:flex-auto @max-md:px-3"
            data-testid="secrets-export"
            @click="showExport = true">
            <DownloadIcon class="h-4 w-4" />
            Export
          </DbButton>
          <template v-if="canWrite">
            <DbButton
              class="whitespace-nowrap @max-md:flex-auto @max-md:px-3"
              data-testid="secrets-import"
              @click="showImport = true">
              <UploadIcon class="h-4 w-4" />
              Import
            </DbButton>
            <DbButton
              variant="primary"
              class="whitespace-nowrap @max-md:flex-auto @max-md:px-3"
              data-testid="secrets-add"
              @click="openCreate">
              <PlusIcon class="h-4 w-4" />
              Add secret
            </DbButton>
          </template>
        </div>
        <div v-else class="flex w-full justify-end gap-2 @md:w-auto">
          <DbButton
            class="@max-md:flex-1"
            :disabled="editorSaving || editorContent === null"
            data-testid="env-editor-generate"
            @click="openGenerator">
            <KeyIcon class="h-4 w-4" />
            Generate
          </DbButton>
          <DbButton
            variant="ghost"
            class="@max-md:flex-1"
            :disabled="editorSaving || !editorDirty"
            data-testid="env-editor-revert"
            @click="discardDraft">
            Revert
          </DbButton>
          <DbButton
            variant="primary"
            class="@max-md:flex-1"
            :disabled="!editorCanSave"
            :loading="editorSaving"
            data-testid="env-editor-save"
            @click="saveDraft">
            Save
          </DbButton>
        </div>
      </div>
    </div>

    <!-- Table view -->
    <template v-if="view === 'table'">
      <DbExpand gap="1rem">
        <DbAlert v-if="actionError">
          {{ actionError }}
        </DbAlert>
      </DbExpand>

      <div
        v-if="loading"
        class="overflow-hidden rounded-card border border-line bg-panel"
        data-testid="secrets-skeleton">
        <div
          v-for="i in 5"
          :key="i"
          class="flex h-12 items-center gap-6 border-b border-line-soft px-4 last:border-b-0">
          <DbSkeleton class="h-4 w-40" />
          <DbSkeleton class="h-4 w-32" />
          <DbSkeleton class="ml-auto h-4 w-20" />
        </div>
      </div>

      <DbAlert v-else-if="loadError">
        {{ loadError }}
      </DbAlert>

      <template v-else-if="showChecklist">
        <!-- A dropped file that isn't a .env file says so here. -->
        <DbExpand gap="1rem">
          <DbAlert
            v-if="dropImport.fileError.value"
            class="max-w-180"
            data-testid="drop-file-error">
            {{ dropImport.fileError.value }}
          </DbAlert>
        </DbExpand>
        <DbSkeleton
          v-if="emptyView === 'loading'"
          class="h-48 w-full max-w-180 rounded-card"
          data-testid="empty-skeleton" />
        <FirstRunChecklist
          v-else-if="emptyView === 'first-run'"
          :project-name="projectName"
          :environment-name="environmentName"
          :environment-names="environmentNames"
          :importing="dropImport.parsing.value"
          @choose-file="showImport = true"
          @drop-file="dropImport.processFile"
          @paste-env="switchView('editor')"
          @add-one="openCreate" />
        <EmptyEnvironmentStart
          v-else-if="copySources"
          :project-name="projectName"
          :environment-name="environmentName"
          :sources="copySources"
          :importing="dropImport.parsing.value"
          @review="(source, values) => (copyRequest = { source, values })"
          @choose-file="showImport = true"
          @drop-file="dropImport.processFile"
          @paste-env="switchView('editor')"
          @add-one="openCreate" />
      </template>

      <!-- Someone who can't write: say why, and where to ask. -->
      <div
        v-else-if="secrets && secrets.length === 0"
        class="mx-auto mt-6 flex w-full max-w-[600px] flex-col items-center gap-3 rounded-card border border-dashed border-line bg-panel/50 px-8 py-12 text-center"
        data-testid="secrets-read-only-empty">
        <div
          class="flex h-11 w-11 items-center justify-center rounded-control border border-line bg-raised text-ink-muted">
          <KeyIcon class="h-5 w-5" />
        </div>
        <h3 class="text-base font-semibold text-ink-strong">
          <span class="font-mono">{{ environmentName }}</span> has no secrets
          yet
        </h3>
        <p class="max-w-md text-sm text-ink-muted">
          {{ canRead ? "You can read" : "You can see the keys in" }}
          <span class="font-mono">{{ environmentName }}</span
          >, but adding secrets needs write access. A project manager of
          <span class="font-mono">{{ projectName }}</span> can add them or
          change your access.
        </p>
        <DbButton v-if="canOpenAccess" class="mt-1" @click="openProjectAccess">
          <ShieldIcon class="h-4 w-4" />
          See who has access
        </DbButton>
        <p v-if="canRead" class="max-w-md text-sm text-ink-faint">
          Once secrets are here,
          <span class="font-mono"
            >dopbase run {{ projectName }}/{{ environmentName }}</span
          >
          works for you too.
        </p>
      </div>

      <SecretsTable
        v-else-if="secrets && visibleSecrets"
        :secrets="visibleSecrets"
        :filter="filter"
        :environment-id="environmentId"
        :can-read="canRead"
        :can-write="canWrite"
        :reference-keys="referenceKeySet"
        :copied-key="copiedKey"
        :revealed-key="revealedKey"
        :revealing-key="revealingKey"
        :revealed-value="revealedValue"
        :revealed-file="revealedFile"
        :reveal-countdown="revealCountdown"
        :show-references="showReferences"
        :revealed-resolved="revealedResolved"
        :resolving-references="resolvingReferences"
        @reveal="reveal"
        @hide="hideRevealed()"
        @download-revealed="controller.downloadRevealed()"
        @download-file="controller.downloadFile"
        @copy-value="controller.copyValue"
        @history="openHistory"
        @edit="openEdit"
        @delete="deleteTarget = $event"
        @update:show-references="controller.setShowReferences"
        @copy-error="actionError = $event"
        @copied="onKeyNamesCopied" />
    </template>

    <!-- Editor view -->
    <template v-else>
      <EnvFileEditorSkeleton
        v-if="editorLoading"
        :subtitle="environmentName"
        :secret-count="secrets?.length" />

      <div v-else-if="editorLoadError" class="flex flex-col items-start gap-3">
        <DbAlert>{{ editorLoadError }}</DbAlert>
        <DbButton size="sm" variant="secondary" @click="openEditor">
          Try again
        </DbButton>
      </div>

      <div
        v-else-if="editorAwaitingReauth"
        class="flex flex-col items-start gap-3"
        data-testid="env-editor-awaiting-reauth">
        <DbAlert tone="info">
          Confirm your password in the dialog to load the secrets for editing.
        </DbAlert>
        <DbButton size="sm" variant="secondary" @click="openEditor">
          Try again
        </DbButton>
      </div>

      <template v-else-if="editorContent !== null">
        <DbAlert
          v-if="hiddenFilesNote"
          tone="info"
          title="File secrets can't be edited here"
          data-testid="env-editor-hidden-files">
          {{ hiddenFilesNote }}
          <button
            type="button"
            class="cursor-pointer text-accent-strong underline-offset-2 hover:underline"
            @click="switchView('table')">
            {{
              editorHiddenFiles.length === 1
                ? "Change it in Table."
                : "Change them in Table."
            }}
          </button>
        </DbAlert>
        <!-- Dry-run confirmation before applying -->
        <DbExpand gap="1rem">
          <div
            v-if="editorDiff"
            ref="summary"
            role="region"
            aria-label="Summary of changes"
            tabindex="-1"
            data-testid="env-editor-diff"
            class="flex flex-col gap-3 rounded-card border border-line bg-panel p-4 focus:outline-none">
            <div class="flex flex-wrap items-center gap-2">
              <DbBadge tone="accent">Validate changes is ok</DbBadge>
              <span class="text-xs text-ink-muted">
                nothing stored yet, review the effect
              </span>
            </div>
            <div
              v-for="group in diffGroups"
              :key="group.label"
              class="rounded-control border px-3 py-2"
              :class="diffGroupClasses[group.label]">
              <p
                class="mb-1 font-mono text-xs font-semibold uppercase tracking-wide"
                :class="diffGroupLabelClasses[group.label]">
                {{ group.label }} ({{ group.keys.length }})
              </p>
              <p class="break-words font-mono text-xs text-ink">
                {{ group.keys.join(", ") || "—" }}
              </p>
            </div>
            <div class="flex flex-wrap items-center justify-end gap-2">
              <DbButton
                variant="ghost"
                :disabled="editorSaving"
                @click="returnToText">
                Back to editing
              </DbButton>
              <DbButton
                variant="primary"
                :loading="editorSaving"
                data-testid="env-editor-apply"
                @click="applyDraft">
                Apply changes
              </DbButton>
            </div>
          </div>
        </DbExpand>
        <EnvFileEditor
          ref="editor"
          v-model="editorContent"
          :issues="editorIssues"
          :disabled="editorSaving"
          :dirty="editorDirty"
          :subtitle="environmentName"
          :references="auth.secretReferences"
          :environment-name="environmentName"
          @save="saveDraft">
          <DbExpand>
            <DbAlert v-if="editorError" class="mt-4">
              {{ editorError }}
            </DbAlert>
          </DbExpand>
        </EnvFileEditor>
      </template>
    </template>

    <GeneratorSheet
      :open="showGenerator"
      :line="generatorLine"
      @insert="insertGenerated"
      @close="showGenerator = false" />

    <!-- Create / edit secret -->
    <SecretFormDialog
      :target="formTarget"
      :secrets="secrets ?? []"
      :reference-keys="referenceKeys"
      :environment-name="environmentName"
      :save="controller.setSecret"
      :generate="controller.generateSecret"
      @close="formTarget = null"
      @saved="formTarget = null"
      @history="openHistory" />

    <!-- Delete secret -->
    <DbConfirmDialog
      :open="deleteTarget !== null"
      title="Delete secret"
      :description="`Deleting '${deleteTarget?.key}' permanently removes its value and its version history. This is recorded in the audit log.`"
      :confirm-word="deleteTarget?.key"
      confirm-label="Delete secret"
      :loading="deleteLoading"
      :error="deleteError"
      @confirm="confirmDelete"
      @close="deleteTarget = null" />

    <!-- Discard unsaved editor changes when switching views -->
    <DbConfirmDialog
      :open="discardTarget !== null"
      title="Discard unsaved changes?"
      description="Your edits in the editor are not saved yet. Switching views discards them."
      confirm-label="Discard changes"
      tone="danger"
      @confirm="confirmDiscardSwitch"
      @close="discardTarget = null" />

    <!-- Version history and rollback -->
    <SecretHistoryDialog
      :environment-id="environmentId"
      :secret-key="historyKey"
      @close="historyKey = null"
      @rolled-back="onRolledBack" />

    <!-- Import / export -->
    <ImportSecretsDialog
      :open="showImport"
      :environment-id="environmentId"
      :environment-name="environmentName"
      @close="showImport = false" />
    <CopySecretsDialog
      :open="copyRequest !== null"
      :environment-id="environmentId"
      :environment-name="environmentName"
      :source="copyRequest?.source ?? null"
      :with-values="copyRequest?.values ?? false"
      @close="copyRequest = null"
      @copied="onCopied" />
    <ExportSecretsDialog
      :open="showExport"
      :environment-name="environmentName"
      :project-name="projectName"
      :action="controller.exportSecretsFile"
      :references="auth.secretReferences"
      @close="showExport = false" />
  </div>
</template>
