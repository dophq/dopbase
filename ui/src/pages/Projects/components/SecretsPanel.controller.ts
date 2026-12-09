import { computed, onUnmounted, ref, watch } from "vue";
import type { Ref } from "vue";
import { useQuery } from "@pinia/colada";
import * as secretsApi from "~/services/secrets.api";
import type {
  ExportSecretsResponse,
  GenerateSpec,
  ImportSecretsResponse,
  SecretFile,
  SecretFileInput,
  SecretMetadata,
} from "~/services/secrets.api";
import { ApiError } from "~/services/http.client";
import { useReauthentication } from "~/composable";
import { useAuthStore } from "~/stores/auth.store";
import { loadFailure, onlyWhen } from "~/queries/helpers";
import { useInvalidate } from "~/queries/invalidate";
import { secretsQuery } from "~/queries/secrets";
import {
  dropLayoutKeys,
  issuesForKeys,
  mergeLayoutValues,
  parseEnvFileLines,
  serializeEnvFile,
  stripLayoutValues,
  type EnvFileIssue,
} from "~/utils/env-file";
import { formatCountdown } from "~/utils/format";
import { copyText } from "~/utils/clipboard";
import { saveBlob } from "~/utils/download";
import { fileBytes } from "~/utils/file-secret";

/** How long a revealed plaintext stays visible in component memory. */
export const REVEAL_SECONDS = 30;

/**
 * Secrets panel controller: metadata listing, secure set/delete, and the
 * recent-password reveal flow with its auto-hide countdown.
 *
 * Revealed plaintext lives only in this component's memory — never in
 * storage, global state or the query cache — and is dropped on route change
 * or unmount. The cached secret list holds keys and metadata only.
 * Copying does not extend the timer.
 *
 * The `.env` editor follows the same discipline: opening it reauthenticates
 * and loads all plaintext into the buffer (via the export endpoint), and
 * the buffer is wiped on close, environment change, or unmount. Saving runs
 * a server dry-run first and persists the value-free layout alongside the
 * entries so comments and ordering survive reloads.
 *
 * File secrets never enter the editor: it loads without them, and its save
 * tells the server to keep them. They are set, revealed and downloaded from
 * the table.
 */
export function useSecretsPanelController(environmentId: Ref<string>) {
  const invalidate = useInvalidate();
  // Keyed by environment, so another one starts empty and a late answer for
  // the previous one never lands here.
  const secretList = useQuery(() =>
    onlyWhen(environmentId.value !== "", secretsQuery(environmentId.value)),
  );
  // A failed reload clears the rows, so nothing acts on keys that may be gone.
  const loadError = loadFailure(secretList, "Could not load secrets.", {
    withData: true,
  });
  const secrets = computed<SecretMetadata[] | null>(() =>
    loadError.value ? null : (secretList.data.value ?? null),
  );
  // Only a first load shows the skeleton; a background refresh keeps the rows.
  const loading = computed(
    () => secretList.isLoading.value && secretList.data.value === undefined,
  );
  const actionError = ref<string | null>(null);
  const { runWithReauth } = useReauthentication();
  const auth = useAuthStore();
  let operationScope = new AbortController();
  let editorScope = new AbortController();
  let editorImportScope = new AbortController();

  /** Narrows the table by key. Kept while switching environments. */
  const filter = ref("");
  const visibleSecrets = computed(() => {
    const query = filter.value.trim().toLowerCase();
    if (!secrets.value || !query) return secrets.value;
    return secrets.value.filter((secret) =>
      secret.key.toLowerCase().includes(query),
    );
  });

  /** The key whose value was just copied, for a short confirmation. */
  const copiedKey = ref<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  const revealedKey = ref<string | null>(null);
  /** The key whose value is on its way, for Reveal, Copy value or Download. */
  const revealingKey = ref<string | null>(null);
  const revealedValue = ref<string | null>(null);
  /** The file tag of the revealed value, when it was stored from a file. */
  const revealedFile = ref<SecretFile | null>(null);
  const revealSecondsLeft = ref(0);
  /**
   * Whether the revealed value shows its `${KEY}` references filled in
   * ({@link revealedResolved}, what apps get). Off, the default, shows it
   * as stored.
   */
  const showReferences = ref(false);
  /** The revealed value with its references filled in, once asked for. */
  const revealedResolved = ref<secretsApi.FilledInValue | null>(null);
  /**
   * Counts reveals, so a filled-in answer that arrives after its value was
   * hidden, or revealed again, is dropped.
   */
  let revealCount = 0;
  /** Whether a filled-in value is on its way, so a second click waits. */
  const resolvingReferences = ref(false);
  let hideTimer: ReturnType<typeof setInterval> | null = null;

  // .env editor state — declared before the environment watch below, which
  // wipes the buffer immediately on mount.
  /** Whether the editor view is active. Content lives only while it is. */
  const editorOpen = ref(false);
  const editorContent = ref<string | null>(null);
  /** The content as last loaded or saved, which is the dirty-check baseline. */
  const editorBaseline = ref<string | null>(null);
  const editorLoading = ref(false);
  const editorLoadError = ref<string | null>(null);
  const editorSaving = ref(false);
  const editorError = ref<string | null>(null);
  /** Dry-run result awaiting confirmation. */
  const editorDiff = ref<ImportSecretsResponse | null>(null);
  /** True when the initial load is parked behind the reauth dialog. */
  const editorAwaitingReauth = ref(false);

  function hideRevealed(): void {
    revealedKey.value = null;
    revealedValue.value = null;
    revealedFile.value = null;
    revealSecondsLeft.value = 0;
    showReferences.value = false;
    revealedResolved.value = null;
    revealCount += 1;
    if (hideTimer) {
      clearInterval(hideTimer);
      hideTimer = null;
    }
  }

  /** Refreshes this environment's list and everything showing its secrets. */
  async function reload(target = environmentId.value): Promise<void> {
    await invalidate.secretsChanged(target);
  }

  // Another environment: drop everything tied to the last one's keys.
  watch(
    environmentId,
    () => {
      operationScope.abort();
      operationScope = new AbortController();
      editorImportScope.abort();
      editorScope.abort();
      editorScope = new AbortController();
      hideRevealed();
      revealingKey.value = null;
      resolvingReferences.value = false;
      wipeEditor();
      actionError.value = null;
    },
    { immediate: true },
  );
  onUnmounted(() => {
    if (copiedTimer) clearTimeout(copiedTimer);
    operationScope.abort();
    editorScope.abort();
    editorImportScope.abort();
    hideRevealed();
    wipeEditor();
  });

  const revealCountdown = computed(() =>
    formatCountdown(revealSecondsLeft.value),
  );

  /**
   * Records a failed action, unless the session is gone: the "Session
   * expired" dialog already says what happened, and a banner behind it
   * would only suggest the save itself was the problem.
   */
  function reportActionError(cause: unknown, fallback: string): void {
    if (!auth.sessionExpired)
      actionError.value = describeError(cause, fallback);
  }

  function describeError(cause: unknown, fallback: string): string {
    if (cause instanceof ApiError && cause.firstCode === "REQUEST_INVALID") {
      return "Keys may use letters, numbers, and '_', and cannot start with a number.";
    }
    if (cause instanceof ApiError && cause.status === 0) {
      return "Cannot reach the Dopbase server.";
    }
    return fallback;
  }

  /**
   * Reads one value for Reveal, Copy value or Download, marking its row as
   * loading meanwhile. Call it inside the reauth action, so no spinner
   * shows behind a password prompt and the retry after it shows it again.
   */
  async function readValue(
    target: string,
    key: string,
    signal: AbortSignal,
  ): Promise<secretsApi.RevealedSecret> {
    revealingKey.value = key;
    try {
      return await secretsApi.revealSecret(target, key);
    } finally {
      // An aborted request belongs to an environment already left, whose
      // reset cleared the flag.
      if (!signal.aborted) revealingKey.value = null;
    }
  }

  async function reveal(key: string): Promise<void> {
    const target = environmentId.value;
    const signal = operationScope.signal;
    actionError.value = null;
    try {
      await runWithReauth(async () => {
        const revealed = await readValue(target, key, signal);
        if (signal.aborted || environmentId.value !== target) return;
        hideRevealed();
        revealedKey.value = revealed.key;
        revealedValue.value = revealed.value;
        revealedFile.value = revealed.file ?? null;
        revealSecondsLeft.value = REVEAL_SECONDS;
        hideTimer = setInterval(() => {
          revealSecondsLeft.value -= 1;
          if (revealSecondsLeft.value <= 0) hideRevealed();
        }, 1000);
      }, signal);
    } catch (cause) {
      if (signal.aborted) return;
      reportActionError(cause, "Could not reveal the secret.");
    }
  }

  /**
   * Shows the revealed value filled in (`on`) or as stored. The filled-in
   * value is a second reveal, asked for once and logged on its own. The
   * countdown keeps running.
   */
  async function setShowReferences(on: boolean): Promise<void> {
    const key = revealedKey.value;
    if (!on || key === null) {
      showReferences.value = false;
      return;
    }
    if (revealedResolved.value !== null) {
      showReferences.value = true;
      return;
    }
    if (resolvingReferences.value) return;
    const target = environmentId.value;
    const signal = operationScope.signal;
    const count = revealCount;
    actionError.value = null;
    try {
      await runWithReauth(async () => {
        resolvingReferences.value = true;
        let revealed: secretsApi.RevealedSecret;
        try {
          revealed = await secretsApi.revealSecret(target, key, {
            resolve: true,
          });
        } finally {
          if (!signal.aborted) resolvingReferences.value = false;
        }
        if (signal.aborted || revealCount !== count) return;
        revealedResolved.value = {
          value: revealed.value,
          unfilled: revealed.unfilled ?? [],
        };
        showReferences.value = true;
      }, signal);
    } catch (cause) {
      if (signal.aborted) return;
      reportActionError(cause, "Could not fill in the references.");
    }
  }

  /**
   * Copies a value without showing it. It reads the value the same way
   * Reveal does, so it asks for the password when needed and is recorded
   * in the audit log.
   */
  async function copyValue(key: string): Promise<void> {
    const target = environmentId.value;
    const signal = operationScope.signal;
    actionError.value = null;
    try {
      await runWithReauth(async () => {
        const revealed = await readValue(target, key, signal);
        if (signal.aborted || environmentId.value !== target) return;
        if (!(await copyText(revealed.value))) {
          actionError.value =
            "The browser blocked the copy. Reveal the value and copy it from there.";
          return;
        }
        copiedKey.value = key;
        if (copiedTimer) clearTimeout(copiedTimer);
        copiedTimer = setTimeout(() => (copiedKey.value = null), 2000);
      }, signal);
    } catch (cause) {
      if (signal.aborted) return;
      reportActionError(cause, "Could not copy the secret.");
    }
  }

  /**
   * Saves a file secret to the user's disk under its own name. It reads the
   * value the way Reveal does, so it asks for confirmation when needed and
   * is recorded in the audit log. A binary file is decoded first, so the
   * download is the file that was uploaded.
   */
  async function downloadFile(key: string): Promise<void> {
    const target = environmentId.value;
    const signal = operationScope.signal;
    actionError.value = null;
    try {
      await runWithReauth(async () => {
        const revealed = await readValue(target, key, signal);
        if (signal.aborted || environmentId.value !== target) return;
        saveBlob(new Blob([fileBytes(revealed)]), revealed.file?.name ?? key);
      }, signal);
    } catch (cause) {
      if (signal.aborted) return;
      reportActionError(cause, "Could not download the file.");
    }
  }

  /**
   * Saves the revealed file to the user's disk. The value is already on
   * the page and its reveal is already in the audit log, so nothing is
   * read again.
   */
  function downloadRevealed(): void {
    const file = revealedFile.value;
    if (revealedValue.value === null || file === null) return;
    saveBlob(
      new Blob([fileBytes({ value: revealedValue.value, file })]),
      file.name,
    );
  }

  /**
   * Saves a value as the next version. With `file`, the value is that
   * file's content and the version carries its name; without it, a file
   * secret becomes a plain value again.
   */
  async function setSecret(
    key: string,
    value: string,
    file?: SecretFileInput,
  ): Promise<void> {
    const target = environmentId.value;
    actionError.value = null;
    try {
      if (file) await secretsApi.setSecret(target, key, value, { file });
      else await secretsApi.setSecret(target, key, value);
      hideOutdatedReveal(target, key);
      await reload(target);
    } catch (cause) {
      reportActionError(cause, "Could not save the secret.");
      throw cause;
    }
  }

  /**
   * A value revealed for `key` before a write is no longer the current
   * one, and copying it by mistake is easy, so it is hidden.
   */
  function hideOutdatedReveal(target: string, key: string): void {
    if (environmentId.value === target && revealedKey.value === key)
      hideRevealed();
  }

  /** Has the server make the next version's value. */
  async function generateSecret(
    key: string,
    generate: GenerateSpec,
  ): Promise<void> {
    const target = environmentId.value;
    actionError.value = null;
    try {
      await secretsApi.generateSecret(target, key, generate);
      hideOutdatedReveal(target, key);
      await reload(target);
    } catch (cause) {
      reportActionError(cause, "Could not save the secret.");
      throw cause;
    }
  }

  async function deleteSecret(key: string): Promise<void> {
    const target = environmentId.value;
    actionError.value = null;
    try {
      await secretsApi.deleteSecret(target, key);
      hideOutdatedReveal(target, key);
      // Even after a switch: the cached list for `target` still has the key.
      await reload(target);
    } catch (cause) {
      reportActionError(cause, "Could not delete the secret.");
      throw cause;
    }
  }

  /**
   * Reauthenticates and returns a serialized export for the owning dialog.
   * With `resolve`, references are filled in as an app gets them.
   */
  async function exportSecretsFile(
    signal?: AbortSignal,
    { resolve = false }: { resolve?: boolean } = {},
  ): Promise<string> {
    const target = environmentId.value;
    let response: ExportSecretsResponse | undefined;
    await runWithReauth(async () => {
      response = await secretsApi.exportSecrets(
        target,
        resolve ? { references: "resolve" } : {},
      );
    }, signal);
    if (response === undefined) throw new Error("The export returned no data.");
    return serializeEnvFile(response.entries);
  }

  // -------------------------------------------------------------------------
  // .env editor
  // -------------------------------------------------------------------------

  function wipeEditor(): void {
    editorOpen.value = false;
    editorContent.value = null;
    editorBaseline.value = null;
    editorLoading.value = false;
    editorLoadError.value = null;
    editorSaving.value = false;
    editorError.value = null;
    editorDiff.value = null;
    editorAwaitingReauth.value = false;
  }

  /** Keys that hold a file. The editor leaves them out and never sets them. */
  const fileSecretKeys = computed(() =>
    (secrets.value ?? [])
      .filter((secret) => secret.file !== undefined)
      .map((secret) => secret.key),
  );

  const parsedEditor = computed(() =>
    editorContent.value === null
      ? { entries: [], issues: [] as EnvFileIssue[] }
      : parseEnvFileLines(editorContent.value),
  );
  // A typed key that belongs to a hidden file secret blocks saving: the
  // person can't see that the key is taken, so it is likely a mistake.
  const editorIssues = computed<EnvFileIssue[]>(() =>
    editorContent.value === null
      ? []
      : [
          ...parsedEditor.value.issues,
          ...issuesForKeys(
            editorContent.value,
            fileSecretKeys.value,
            (key) => `${key} is a file secret. Change it in Table.`,
          ),
        ].sort((a, b) => a.line - b.line),
  );
  const editorEntries = computed(() => parsedEditor.value.entries);
  const editorDirty = computed(
    () =>
      editorContent.value !== null &&
      editorContent.value !== editorBaseline.value,
  );
  const editorCanSave = computed(
    () =>
      editorDirty.value &&
      editorIssues.value.length === 0 &&
      !editorLoading.value &&
      !editorSaving.value,
  );

  /**
   * Opens the editor: loads the stored layout (values-free) and, behind
   * reauthentication, the current plaintext values, then merges both into
   * the editable buffer. With no stored layout yet, a fresh `KEY=` slot
   * layout is generated from the current keys. When the value load is
   * parked behind the reauthentication dialog, the buffer is filled by the
   * parked retry once the password is confirmed.
   */
  async function openEditor(): Promise<void> {
    const target = environmentId.value;
    editorScope.abort();
    editorScope = new AbortController();
    const signal = editorScope.signal;
    editorOpen.value = true;
    editorLoading.value = true;
    editorLoadError.value = null;
    editorDiff.value = null;
    editorError.value = null;
    editorAwaitingReauth.value = false;
    let loaded = false;
    try {
      const stored = await secretsApi.getEnvLayout(target);
      if (signal.aborted || environmentId.value !== target) return;
      await runWithReauth(
        async () => {
          // The merge happens inside the closure so a parked reauthentication
          // retry fills the buffer when the password is confirmed.
          if (!editorOpen.value || signal.aborted) return;
          const exported = await secretsApi.exportSecrets(target, {
            files: "exclude",
          });
          if (signal.aborted || environmentId.value !== target) return;
          // Also drop whatever the answer or the list on this page marks
          // as a file, in case the server sent one anyway.
          const hidden = new Set([
            ...fileSecretKeys.value,
            ...Object.keys(exported.files ?? {}),
          ]);
          const content = mergeLayoutValues(
            dropLayoutKeys(stored.layout, hidden),
            exported.entries.filter((entry) => !hidden.has(entry.key)),
          );
          editorContent.value = content;
          editorBaseline.value = content;
          editorAwaitingReauth.value = false;
          loaded = true;
        },
        signal,
        () => {
          if (!signal.aborted && environmentId.value === target) {
            editorLoading.value = false;
            editorAwaitingReauth.value = true;
          }
        },
      );
    } catch (cause) {
      if (signal.aborted) return;
      editorLoadError.value = describeError(
        cause,
        "Could not load the secrets for editing.",
      );
    } finally {
      if (!signal.aborted && environmentId.value === target) {
        editorLoading.value = false;
      }
    }
    if (
      !signal.aborted &&
      environmentId.value === target &&
      !loaded &&
      editorLoadError.value === null
    ) {
      editorAwaitingReauth.value = true;
    }
  }

  function closeEditor(): void {
    cancelEditorImport();
    editorScope.abort();
    editorScope = new AbortController();
    wipeEditor();
  }

  function cancelEditorImport(): void {
    editorImportScope.abort();
    editorImportScope = new AbortController();
    editorSaving.value = false;
    editorDiff.value = null;
  }

  watch(editorContent, cancelEditorImport, { flush: "sync" });

  /** Previews or applies the captured editor draft after password confirmation. */
  async function importDraft(dryRun: boolean): Promise<boolean> {
    if (editorContent.value === null || editorSaving.value) return false;
    if (dryRun ? !editorCanSave.value : editorDiff.value === null) return false;
    const target = environmentId.value;
    const content = editorContent.value;
    const signal = editorImportScope.signal;
    const request = {
      mode: "replace" as const,
      dryRun,
      // The editor never shows file secrets, so its replace must keep them.
      keepFiles: true,
      entries: editorEntries.value.map(({ key, value }) => ({ key, value })),
      ...(dryRun
        ? {}
        : {
            envLayout: stripLayoutValues(content),
            expectedRevision: editorDiff.value!.revision,
          }),
    };
    editorSaving.value = true;
    editorError.value = null;
    try {
      await runWithReauth(async () => {
        const result = await secretsApi.importSecrets(target, request, signal);
        if (signal.aborted || environmentId.value !== target) return;
        if (dryRun) {
          editorDiff.value = result;
        } else {
          editorBaseline.value = content;
          editorDiff.value = null;
          hideRevealed();
          await reload(target);
        }
      }, signal);
      return !signal.aborted && environmentId.value === target;
    } catch (cause) {
      if (
        signal.aborted ||
        environmentId.value !== target ||
        (cause instanceof DOMException && cause.name === "AbortError")
      )
        return false;
      if (cause instanceof ApiError && cause.hasCode("IMPORT_PREVIEW_STALE")) {
        editorDiff.value = null;
        editorError.value = "The secrets changed. Preview your changes again.";
      } else if (cause instanceof ApiError && cause.hasCode("SECRET_IS_FILE")) {
        // Someone uploaded a file under one of these keys meanwhile. The
        // list refresh marks the line.
        editorDiff.value = null;
        editorError.value =
          "One of these keys now holds a file. Remove its line and change it in Table.";
        void reload(target);
      } else {
        editorError.value = describeError(
          cause,
          dryRun
            ? "The changes are not valid. Check the editor and try again."
            : "The changes could not be saved. Nothing may have changed — review and try again.",
        );
      }
      return false;
    } finally {
      if (!signal.aborted && environmentId.value === target)
        editorSaving.value = false;
    }
  }

  function saveDraft(): Promise<boolean> {
    return importDraft(true);
  }

  function applyDraft(): Promise<boolean> {
    return importDraft(false);
  }

  /** Reverts the buffer to the last loaded or saved content. */
  function discardDraft(): void {
    cancelEditorImport();
    if (editorBaseline.value !== null)
      editorContent.value = editorBaseline.value;
    editorDiff.value = null;
    editorError.value = null;
  }

  /** Returns from the confirmation summary to the buffer. */
  function backToEditing(): void {
    cancelEditorImport();
  }

  return {
    secrets,
    loading,
    loadError,
    actionError,
    /** Refetches the metadata listing (e.g. after a full-page import). */
    reload,
    filter,
    visibleSecrets,
    copiedKey,
    copyValue,
    revealedKey,
    revealingKey,
    revealedValue,
    revealedFile,
    revealCountdown,
    showReferences,
    revealedResolved,
    resolvingReferences,
    setShowReferences,
    hideRevealed,
    reveal,
    downloadFile,
    downloadRevealed,
    setSecret,
    generateSecret,
    deleteSecret,
    exportSecretsFile,
    editorOpen,
    editorContent,
    editorLoading,
    editorLoadError,
    editorAwaitingReauth,
    editorSaving,
    editorError,
    editorDiff,
    editorIssues,
    editorEntries,
    editorHiddenFiles: fileSecretKeys,
    editorDirty,
    editorCanSave,
    openEditor,
    closeEditor,
    saveDraft,
    applyDraft,
    discardDraft,
    backToEditing,
  };
}

export type SecretsPanelController = ReturnType<
  typeof useSecretsPanelController
>;
