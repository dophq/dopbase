import type { Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { printVar } from "../harness/helpers.ts";
import {
  about,
  expect,
  step,
  test,
  useServer,
  type Environment,
} from "../harness/index.ts";
import { confirmPasswordWhenAsked, dialog, setCheckbox } from "./support.ts";

// References are off unless the server turns them on.
const app = useServer({
  env: { DOPBASE_SECRET_REFERENCES: "true", DOPBASE_SECRET_EDITOR: "true" },
});

const secretsUrl = (env: Environment) =>
  `/projects/${env.projectName}/${env.name}/secrets`;

/** What `dopbase run` puts in `key`, as root. */
function runValue(env: Environment, key: string): Promise<string> {
  return app.cli(["run", env.ref, "--", ...printVar(key)]).stdout();
}

/** Puts the caret at the end of a text box. */
async function caretToEnd(box: ReturnType<Page["getByRole"]>): Promise<void> {
  await box.click();
  await box.evaluate((element) => {
    const area = element as HTMLTextAreaElement;
    area.setSelectionRange(area.value.length, area.value.length);
  });
}

/**
 * Gives the reference that ends at the caret a fallback, then picks its key
 * again. The caret ends up after the key, inside the reference.
 */
async function pickBeforeFallback(
  box: ReturnType<Page["getByRole"]>,
  list: ReturnType<Page["getByRole"]>,
): Promise<void> {
  await box.press("ArrowLeft");
  await box.pressSequentially(":-x");
  for (let presses = 0; presses < 3; presses++) await box.press("ArrowLeft");
  await box.press("Backspace");
  await expect(list).toBeVisible();
  await box.press("Enter");
}

/**
 * The widths, from 320px to as wide as the box can get, where a character of
 * the coloured copy isn't where the text box has it. A caret at such a width
 * is drawn off its text. The box must hold one line, in view.
 */
async function misalignedWidths(
  box: ReturnType<Page["getByRole"]>,
): Promise<number[]> {
  return box.evaluate(async (element) => {
    const area = element as HTMLTextAreaElement;
    const layers = area.parentElement!;
    const copy = layers.firstElementChild!;
    const misaligned = () => {
      const nodes = document.createTreeWalker(copy, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      let offset = 0;
      for (let node = nodes.nextNode(); node; node = nodes.nextNode()) {
        // The line number in the editor's gutter isn't part of the text.
        if (node.parentElement!.closest(".select-none")) continue;
        for (let at = 0; at < node.textContent!.length; at++) {
          if (offset === area.value.length) return false;
          range.setStart(node, at);
          range.setEnd(node, at + 1);
          const { left, top, width, height } = range.getBoundingClientRect();
          const hit = document.caretPositionFromPoint(
            left + width / 4,
            top + height / 2,
          );
          if (hit?.offsetNode !== area || hit.offset !== offset) return true;
          offset++;
        }
      }
      return offset !== area.value.length;
    };
    const widths: number[] = [];
    const widest = layers.parentElement!.clientWidth;
    for (let width = 320; width <= widest; width++) {
      layers.style.width = `${width}px`;
      if (misaligned()) widths.push(width);
    }
    layers.style.width = "";
    return widths;
  });
}

async function openSecrets(page: Page, env: Environment): Promise<void> {
  await app.signIn(page);
  await confirmPasswordWhenAsked(page);
  await page.goto(secretsUrl(env));
  await expect(page.getByText("DB_USER", { exact: true })).toBeVisible();
}

test(
  "build DB_URL from other secrets with suggestions after ${",
  {
    tag: "@secrets",
    annotation: about(
      "In Add secret, typing ${ lists this environment's keys and Enter inserts one. A name that matches no secret gets a note with the closest key, which fixes it in one click, and never blocks Save. Undo takes an inserted key out again. The hint shows how to write a fallback. Hovering the dots says what a click does. Reveal shows the value as written with its references coloured, turning Show references on shows it filled in, and `dopbase run` gets it filled in.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    const user = await app.make.secret(env, "DB_USER");
    const pass = await app.make.secret(env, "DB_PASS");
    await openSecrets(page, env);
    const add = dialog(page, "Add secret");
    const value = add.getByRole("textbox", { name: "Value" });
    // The list floats over the page, at the caret.
    const suggestions = page.getByRole("listbox", { name: "Secrets in dev" });

    await step("Click Add secret and type the key DB_URL", async () => {
      await page.getByRole("button", { name: "Add secret" }).click();
      await add.getByLabel("Key").fill("DB_URL");
    });
    await step(
      "The hint under Value shows how to write a fallback",
      async () => {
        await expect(add).toContainText(
          "${PORT:-5432} gives 5432 when PORT is missing or empty.",
        );
      },
    );
    await step(
      "Type pgsql://${DB_ in Value: the keys are offered",
      async () => {
        await value.click();
        await value.pressSequentially("pgsql://${DB_");
        await expect(suggestions.getByRole("option")).toHaveText([
          "DB_PASS",
          "DB_USER",
        ]);
        await expect(page.getByTestId("reference-suggestions")).toContainText(
          "Enter inserts ${DB_PASS}",
        );
      },
    );
    await step("Arrow down and Enter insert ${DB_USER}", async () => {
      await value.press("ArrowDown");
      await value.press("Enter");
      await expect(value).toHaveValue("pgsql://${DB_USER}");
      await expect(suggestions).toBeHidden();
    });
    await step("Undo takes the key out, redo puts it back", async () => {
      await value.press("ControlOrMeta+z");
      await expect(value).toHaveValue("pgsql://${DB_");
      await value.press("ControlOrMeta+Shift+z");
      await expect(value).toHaveValue("pgsql://${DB_USER}");
      await expect(suggestions).toBeHidden();
    });
    await step("Pick a key before a fallback: the list closes", async () => {
      await pickBeforeFallback(value, suggestions);
      await expect(value).toHaveValue("pgsql://${DB_USER:-x}");
      await expect(suggestions).toBeHidden();
      await value.fill("pgsql://${DB_USER}");
    });
    await step(
      "Escape closes the list and leaves the dialog open",
      async () => {
        await value.pressSequentially(":${");
        await expect(suggestions).toBeVisible();
        await value.press("Escape");
        await expect(suggestions).toBeHidden();
        await expect(add).toBeVisible();
      },
    );
    await step("Finish with a typo: DB_PASSWORD", async () => {
      await value.pressSequentially("DB_PASSWORD}@db:5432/app");
      await expect(value).toHaveValue(
        "pgsql://${DB_USER}:${DB_PASSWORD}@db:5432/app",
      );
    });
    await step("A note names it and offers DB_PASS", async () => {
      const note = add.getByTestId("reference-hint");
      await expect(note).toHaveText(
        /No secret named DB_PASSWORD in dev\. It is delivered as text until one exists\.\s*Use DB_PASS/,
      );
      await expect(
        add.getByRole("button", { name: "Save secret" }),
      ).toBeEnabled();
    });
    await step("Click Use DB_PASS: the name is fixed", async () => {
      await add.getByRole("button", { name: "Use DB_PASS" }).click();
      await expect(value).toHaveValue(
        "pgsql://${DB_USER}:${DB_PASS}@db:5432/app",
      );
      await expect(add.getByTestId("reference-hint")).toBeHidden();
    });
    await step("Undo brings DB_PASSWORD back, redo fixes it", async () => {
      await value.press("ControlOrMeta+z");
      await expect(value).toHaveValue(
        "pgsql://${DB_USER}:${DB_PASSWORD}@db:5432/app",
      );
      await value.press("ControlOrMeta+Shift+z");
      await expect(value).toHaveValue(
        "pgsql://${DB_USER}:${DB_PASS}@db:5432/app",
      );
    });
    await step("Both references are coloured in the box", async () => {
      await expect(
        add.getByTestId("secret-value-overlay").locator("[data-reference]"),
      ).toHaveText(["${DB_USER}", "${DB_PASS}"]);
    });
    await step("Save secret", async () => {
      await add.getByRole("button", { name: "Save secret" }).click();
      await expect(add).toBeHidden();
    });
    await step("Hover the dots: a tip says what a click does", async () => {
      await page.getByRole("button", { name: "Reveal DB_URL" }).hover();
      await expect(page.getByRole("tooltip")).toHaveText(
        /Click to reveal\s*Shows for 30 seconds and is logged\./,
      );
    });
    const text = page.getByTestId("secret-revealed-text");
    const showReferences = page.getByTestId("secret-show-references");
    await step("Reveal DB_URL: as written, references coloured", async () => {
      await page.getByRole("button", { name: "Reveal DB_URL" }).click();
      await expect(text).toHaveText(
        "pgsql://${DB_USER}:${DB_PASS}@db:5432/app",
      );
      await expect(text.locator("[data-reference]")).toHaveText([
        "${DB_USER}",
        "${DB_PASS}",
      ]);
      await expect(page.getByTestId("secret-revealed-hide")).toHaveText(
        /Hide in \d+s/,
      );
      await expect(
        page.getByRole("switch", { name: "Show references" }),
      ).not.toBeChecked();
    });
    await step("Turn Show references on: the value apps get", async () => {
      await showReferences.click();
      await expect(text).toHaveText(`pgsql://${user}:${pass}@db:5432/app`);
      await expect(
        page.getByRole("switch", { name: "Show references" }),
      ).toBeChecked();
    });
    await step("Turn it off again: as written", async () => {
      await showReferences.click();
      await expect(text).toHaveText(
        "pgsql://${DB_USER}:${DB_PASS}@db:5432/app",
      );
    });
    await step("Click Hide in …: the dots come back", async () => {
      await page.getByTestId("secret-revealed-hide").click();
      await expect(text).toBeHidden();
      await expect(
        page.getByRole("button", { name: "Reveal DB_URL" }),
      ).toBeVisible();
    });
    await step(`dopbase run ${env.ref} gets DB_URL filled in`, async () => {
      expect(await runValue(env, "DB_URL")).toBe(
        `pgsql://${user}:${pass}@db:5432/app`,
      );
    });
  },
);

test(
  "the .env editor colours references, suggests keys and notes the rest",
  {
    tag: "@secrets",
    annotation: about(
      "In the Editor view, a reference to a key in the draft is coloured, ${ offers the draft's keys, and a name that matches none gets a note with a one-click fix. Undo takes a picked key out again. Saving keeps the text as written, and `dopbase run` fills it in.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    const user = await app.make.secret(env, "DB_USER");
    const pass = await app.make.secret(env, "DB_PASS");
    await openSecrets(page, env);
    const editor = page.getByRole("textbox", { name: "Edit .env content" });

    await step("Switch to the Editor view", async () => {
      await page.getByRole("radio", { name: "Editor" }).click();
      await expect(editor).toHaveValue(/DB_USER=/);
    });
    await step("Add a line with a typo in a reference", async () => {
      await caretToEnd(editor);
      await editor.pressSequentially(
        "\nREPLICA_URL=pgsql://${DB_USER}:${DB_PASSWORD}@replica",
      );
    });
    await step("A note names the line and the missing key", async () => {
      const hints = page.getByTestId("env-editor-reference-hints");
      await expect(hints).toContainText(
        "no secret named DB_PASSWORD in dev. It is delivered as text until one exists.",
      );
      await hints.getByRole("button", { name: "Use DB_PASS" }).click();
      await expect(hints).toBeHidden();
      await expect(editor).toHaveValue(
        /REPLICA_URL=pgsql:\/\/\$\{DB_USER\}:\$\{DB_PASS\}@replica/,
      );
    });
    await step("Type ${DB_ on a new line: the keys are offered", async () => {
      await caretToEnd(editor);
      await editor.pressSequentially("\nREADONLY_USER=${DB_");
      const list = page.getByRole("listbox", { name: "Secrets in dev" });
      await expect(list.getByRole("option")).toHaveText(["DB_PASS", "DB_USER"]);
      await editor.press("ArrowDown");
      await editor.press("Enter");
      await expect(list).toBeHidden();
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_USER\}$/);
    });
    await step("Swap the key inside ${DB_USER}, undo and redo it", async () => {
      const list = page.getByRole("listbox", { name: "Secrets in dev" });
      for (let presses = 0; presses < 5; presses++)
        await editor.press("ArrowLeft");
      await editor.press("Backspace");
      await editor.pressSequentially("_");
      await expect(list).toBeVisible();
      await editor.press("Enter");
      await expect(list).toBeHidden();
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_PASS\}$/);
      await editor.press("ControlOrMeta+z");
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_USER\}$/);
      await editor.press("ControlOrMeta+Shift+z");
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_PASS\}$/);
      // An open list would take over the arrow keys and Enter.
      await expect(list).toBeHidden();
      await editor.press("ControlOrMeta+z");
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_USER\}$/);
      await expect(list).toBeHidden();
      await editor.press("End");
    });
    await step("Pick a key before a fallback: the list closes", async () => {
      await pickBeforeFallback(
        editor,
        page.getByRole("listbox", { name: "Secrets in dev" }),
      );
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_USER:-x\}$/);
      await expect(
        page.getByRole("listbox", { name: "Secrets in dev" }),
      ).toBeHidden();
      await editor.press("End");
    });
    await step("Tab adds two spaces, undo takes them out", async () => {
      await editor.press("Tab");
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_USER:-x\} {2}$/);
      await editor.press("ControlOrMeta+z");
      await expect(editor).toHaveValue(/READONLY_USER=\$\{DB_USER:-x\}$/);
    });
    await step(
      "Move through the finished ${DB_USER} with the keys",
      async () => {
        const list = page.getByRole("listbox", { name: "Secrets in dev" });
        const line = () => page.getByTestId("env-editor").getByText(/^Ln \d+/);
        const before = await editor.inputValue();
        for (let presses = 0; presses < 4; presses++)
          await editor.press("ArrowLeft");
        await expect(list).toBeHidden();
        const at = Number((await line().innerText()).match(/\d+/)![0]);
        await editor.press("ArrowUp");
        await expect(line()).toHaveText(new RegExp(`^Ln ${at - 1},`));
        expect(await editor.inputValue()).toBe(before);
      },
    );
    await step("References to keys in the draft are coloured", async () => {
      await expect(
        page.getByTestId("env-editor").locator(".text-accent-strong", {
          hasText: "${DB_PASS}",
        }),
      ).toHaveCount(1);
    });
    await step("Save and apply the changes", async () => {
      await page.getByTestId("env-editor-save").click();
      await page.getByTestId("env-editor-apply").click();
      await expect(page.getByText("saved", { exact: true })).toBeVisible();
    });
    await step(`dopbase run ${env.ref} fills in both new values`, async () => {
      expect(await runValue(env, "REPLICA_URL")).toBe(
        `pgsql://${user}:${pass}@replica`,
      );
      expect(await runValue(env, "READONLY_USER")).toBe(user);
    });
  },
);

test(
  "a long value with many references wraps the same in the box and its colours",
  {
    tag: "@secrets",
    annotation: about(
      "The .env editor and the Value box draw a coloured copy of the text under a transparent text box. Both must break lines at the same character at any width, or the caret shows up in the wrong place.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "DB_USER");
    await page.setViewportSize({ width: 1600, height: 1000 });
    await openSecrets(page, env);
    // Only references to a key that exists are coloured, each in its own span.
    const references = (key: string) => `\${${key}}:\${${key}}@`.repeat(10);

    await step("In the .env editor", async () => {
      await page.getByRole("radio", { name: "Editor" }).click();
      const editor = page.getByRole("textbox", { name: "Edit .env content" });
      await expect(editor).toHaveValue(/DB_USER=/);
      await editor.fill(`LONG=${references("LONG")}`);
      expect(await misalignedWidths(editor)).toEqual([]);
    });
    await step("In the Value box of Add secret", async () => {
      await page.getByRole("radio", { name: "Table" }).click();
      await page.getByRole("button", { name: "Discard" }).click();
      await page.getByRole("button", { name: "Add secret" }).click();
      const box = page.getByRole("textbox", { name: "Value" });
      await box.fill(references("DB_USER"));
      expect(await misalignedWidths(box)).toEqual([]);
    });
  },
);

test(
  "Export downloads final values unless Keep references is ticked",
  {
    tag: "@export",
    annotation: about(
      "The Export dialog has a Keep references box while references are on. Without it the .env file has the values apps get; with it, ${KEY} as stored.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    const user = await app.make.secret(env, "DB_USER");
    await app.make.secret(env, "DB_URL", "pgsql://${DB_USER}@db");
    await openSecrets(page, env);
    const exportDialog = dialog(page, "Export secrets");
    const keep = exportDialog.getByRole("checkbox", {
      name: "Keep references",
    });

    const download = async (): Promise<string> => {
      const saved = page.waitForEvent("download");
      await exportDialog.getByRole("button", { name: "Download .env" }).click();
      return readFile(await (await saved).path(), "utf8");
    };

    await step("Click Export: Keep references is there, unticked", async () => {
      await page.getByRole("button", { name: "Export" }).click();
      await expect(keep).not.toBeChecked();
    });
    await step("Download .env: DB_URL is filled in", async () => {
      expect(await download()).toContain(`DB_URL=pgsql://${user}@db`);
    });
    await step("Tick Keep references and download again", async () => {
      await page.getByRole("button", { name: "Export" }).click();
      await setCheckbox(keep, true);
      expect(await download()).toContain('DB_URL="pgsql://${DB_USER}@db"');
    });
  },
);

test(
  "a file secret is never coloured or offered",
  {
    tag: "@secrets",
    annotation: about(
      "File secrets are invisible to references: Add secret doesn't offer them after ${.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "DB_USER");
    await app.api.must("PUT", `/environments/${env.id}/secrets/TLS_CERT`, {
      value: "certificate",
      file: { name: "server.pem", encoding: "text" },
    });
    await openSecrets(page, env);
    await step("Open Add secret and type ${ in Value", async () => {
      await page.getByRole("button", { name: "Add secret" }).click();
      const add = dialog(page, "Add secret");
      const value = add.getByRole("textbox", { name: "Value" });
      await value.click();
      await value.pressSequentially("${");
      await expect(page.getByRole("option")).toHaveText(["DB_USER"]);
    });
    await step("Close it", async () => {
      await page.keyboard.press("Escape");
      await page.keyboard.press("Escape");
      await expect(dialog(page, "Add secret")).toBeHidden();
    });
  },
);
