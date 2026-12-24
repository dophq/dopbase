import { createApp, h } from "vue";
import { afterEach, describe, expect, it } from "vitest";
import EnvFileEditorSkeleton from "./EnvFileEditorSkeleton.vue";

let app: ReturnType<typeof createApp> | null = null;

afterEach(() => {
  app?.unmount();
  app = null;
  document.body.replaceChildren();
});

/** The number in front of the last line drawn while `secretCount` load. */
function lastLine(secretCount: number): string | undefined {
  const host = document.createElement("div");
  document.body.append(host);
  app = createApp(() => h(EnvFileEditorSkeleton, { secretCount }));
  app.mount(host);
  return Array.from(host.querySelectorAll("span.select-none"))
    .at(-1)
    ?.textContent?.trim();
}

describe("EnvFileEditorSkeleton", () => {
  it.each([
    ["fills the smallest editor when there are few secrets", 2, "7"],
    ["draws a line for each secret", 30, "30"],
    ["stops at 120 lines in a huge environment", 500, "120"],
  ])("%s", (_, secrets, lines) => {
    expect(lastLine(secrets)).toBe(lines);
  });
});
