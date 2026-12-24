<script setup lang="ts">
import { useEditorView } from "./editor-view";

/**
 * EnvFileEditorSkeleton — the editor's frame with placeholder `.env` lines,
 * shown while the secrets load. The tab bar, code area, drag bar and status bar copy
 * EnvFileEditor's classes so nothing moves when the content arrives: change
 * them together.
 */
withDefaults(
  defineProps<{
    /** Contextual subtitle (e.g. the environment name) in the tab. */
    subtitle?: string;
  }>(),
  { subtitle: "" },
);

const { height } = useEditorView();

/**
 * Bar widths in `ch`, one entry per line. Seven lines are as many as fit
 * the editor's 12rem minimum height; an eighth would be cut off there.
 */
const LINES: Array<{ comment?: number; key?: number; value?: number }> = [
  { comment: 11 },
  { key: 17, value: 24 },
  { key: 4, value: 5 },
  { key: 12, value: 20 },
  {},
  { key: 9, value: 16 },
  { key: 10, value: 26 },
];

/** Each line pulses this much after the one above, so the pulse runs down. */
const STAGGER_MS = 120;
</script>

<template>
  <div
    data-testid="env-editor-skeleton"
    aria-busy="true"
    data-fill-page
    class="flex flex-col overflow-hidden rounded-card border border-line bg-panel"
    :class="height === null ? 'flex-1' : ''">
    <div
      aria-hidden="true"
      class="flex items-center gap-2 border-b border-line-soft bg-panel px-3 py-2">
      <span class="font-mono text-xs text-ink-strong">.env</span>
      <span v-if="subtitle" class="truncate text-xs text-ink-faint">
        {{ subtitle }}
      </span>
      <span class="ml-auto font-mono text-xs text-ink-faint">dotenv</span>
    </div>

    <div
      aria-hidden="true"
      class="min-h-[12rem] flex-1 overflow-hidden bg-canvas"
      :style="
        height === null ? undefined : { flex: 'none', height: `${height}px` }
      ">
      <div class="py-3 font-mono text-xs leading-relaxed">
        <!-- Line 1 is highlighted because the editor opens with the caret
             there, so the first frame of content matches this one. -->
        <div v-for="(line, index) in LINES" :key="index" class="flex">
          <span
            class="w-[6ch] shrink-0 select-none border-r border-line-soft bg-panel pr-[1ch] text-right"
            :class="index === 0 ? 'text-ink-strong' : 'text-ink-faint'"
            >{{ index + 1 }}</span
          >
          <span
            class="flex min-w-0 flex-1 items-center gap-[1ch] overflow-hidden px-[1ch] motion-safe:animate-pulse"
            :class="index === 0 ? 'bg-raised' : ''"
            :style="{ animationDelay: `${index * STAGGER_MS}ms` }">
            <span
              v-if="line.comment"
              class="h-2 shrink rounded-xs bg-ink-strong/8"
              :style="{ width: `${line.comment}ch` }" />
            <template v-if="line.key">
              <span
                class="h-2 shrink-0 rounded-xs bg-accent-strong/30"
                :style="{ width: `${line.key}ch` }" />
              <span
                class="h-2 shrink rounded-xs bg-ink-strong/15"
                :style="{ width: `${line.value}ch` }" />
            </template>
          </span>
        </div>
      </div>
    </div>

    <div
      aria-hidden="true"
      class="flex h-2.5 shrink-0 items-center justify-center border-t border-line-soft bg-panel">
      <span class="h-0.5 w-8 rounded-full bg-line-strong" />
    </div>

    <div
      class="flex flex-wrap items-center gap-x-3 gap-y-0.5 border-t border-line-soft bg-panel px-3 py-1.5 font-mono text-xs text-ink-faint">
      <span role="status">Loading secrets…</span>
      <span aria-hidden="true" class="ml-auto hidden sm:inline">
        ENV · UTF-8
      </span>
    </div>
  </div>
</template>
