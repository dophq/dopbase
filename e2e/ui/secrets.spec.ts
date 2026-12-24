import {
  about,
  expect,
  step,
  test,
  useServer,
  type Environment,
} from "../harness/index.ts";
import {
  chooseAction,
  confirmPasswordWhenAsked,
  dialog,
  setCheckbox,
  typeToConfirm,
} from "./support.ts";
import type { Locator, Page } from "@playwright/test";
import { readFile } from "node:fs/promises";
import { auditEvents } from "../api/support.ts";

// The Editor view steps need DOPBASE_SECRET_EDITOR.
const app = useServer({ env: { DOPBASE_SECRET_EDITOR: "true" } });

const secretsUrl = (env: Environment) =>
  `/projects/${env.projectName}/${env.name}/secrets`;

/** The revealed value row under a secret, once Reveal was clicked. */
async function expectRevealed(page: Page, value: string): Promise<void> {
  await expect(page.getByText(value, { exact: true })).toBeVisible();
}

test(
  "add, edit, reveal and delete a secret",
  {
    tag: "@secrets",
    annotation: about(
      "A new secret is saved as v1, editing stores v2, Reveal shows the current value under its countdown with a Copy button, scrolls sideways when it is longer than its cell and stops growing after eight lines, and Delete removes the key after it is typed.",
    ),
  },
  async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const env = await app.make.environment();
    // A secret already there, so the table and its toolbar are shown.
    await app.make.secret(env, "EXISTING_KEY");
    const first = app.value();
    // Longer than the Value column is wide.
    const second = `${app.value()}${"0123456789".repeat(40)}`;
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    await step("Open dev secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(page.getByText("EXISTING_KEY")).toBeVisible();
    });
    await step("Click Add secret and save DATABASE_URL", async () => {
      await page.getByRole("button", { name: "Add secret" }).click();
      const add = dialog(page, "Add secret");
      await add.getByLabel("Key").fill("DATABASE_URL");
      await add.getByRole("textbox", { name: "Value" }).fill(first);
      await add.getByRole("button", { name: "Save secret" }).click();
      await expect(add).toBeHidden();
    });
    await step("DATABASE_URL is listed as v1", async () => {
      await expect(
        page.getByRole("row", { name: /^Select DATABASE_URL .* v1 / }),
      ).toBeVisible();
    });
    await step("Click Reveal on DATABASE_URL", async () => {
      await page.getByRole("button", { name: "Reveal DATABASE_URL" }).click();
    });
    await step("The value is shown", async () => {
      await expectRevealed(page, first);
    });
    await step(
      "The countdown and Copy sit above it, and Copy copies it",
      async () => {
        const revealed = page.getByTestId("secret-revealed-value");
        await expect(revealed).toContainText(/\d+s/);
        await expect(page.getByTestId("secret-revealed-text")).toHaveText(
          first,
        );
        await revealed.getByRole("button", { name: "Copy" }).click();
        await expect(
          revealed.getByRole("button", { name: "Copied" }),
        ).toBeVisible();
        await expect
          .poll(() => page.evaluate(() => navigator.clipboard.readText()))
          .toBe(first);
      },
    );
    await step("Choose Edit value and save a new value", async () => {
      await chooseAction(page, "Actions for DATABASE_URL", "Edit value");
      const edit = dialog(page, "Update secret");
      await expect(
        edit.getByText("Saving stores the new value as v2"),
      ).toBeVisible();
      await edit.getByRole("textbox", { name: "Value" }).fill(second);
      await edit.getByRole("button", { name: "Save new version" }).click();
      await expect(edit).toBeHidden();
    });
    await step("DATABASE_URL is now v2", async () => {
      await expect(
        page.getByRole("row", { name: /^Select DATABASE_URL .* v2 / }),
      ).toBeVisible();
    });
    await step("Reveal shows the new value", async () => {
      const reveal = page.getByRole("button", { name: "Reveal DATABASE_URL" });
      if (await reveal.isVisible()) await reveal.click();
      await expectRevealed(page, second);
    });
    await step("The long value scrolls sideways inside its cell", async () => {
      const text = page.getByTestId("secret-revealed-text");
      const overflow = () =>
        text.evaluate((node) => node.scrollWidth - node.clientWidth);
      expect(await overflow()).toBeGreaterThan(0);
      await text.evaluate((node) => node.scrollTo({ left: node.scrollWidth }));
      expect(await text.evaluate((node) => node.scrollLeft)).toBe(
        await overflow(),
      );
      // The page itself doesn't grow wider.
      expect(
        await page.evaluate(
          () =>
            document.documentElement.scrollWidth <=
            document.documentElement.clientWidth,
        ),
      ).toBe(true);
    });
    await step("Save a JSON value with many lines and reveal it", async () => {
      const json = JSON.stringify(
        Object.fromEntries(
          Array.from({ length: 40 }, (_, index) => [`key${index}`, second]),
        ),
        null,
        2,
      );
      await chooseAction(page, "Actions for DATABASE_URL", "Edit value");
      const edit = dialog(page, "Update secret");
      await edit.getByRole("textbox", { name: "Value" }).fill(json);
      await edit.getByRole("button", { name: "Save new version" }).click();
      await expect(edit).toBeHidden();
      const reveal = page.getByRole("button", { name: "Reveal DATABASE_URL" });
      if (await reveal.isVisible()) await reveal.click();
      await expect(page.getByTestId("secret-revealed-text")).toHaveText(json);
    });
    await step(
      "The box stops at eight lines and scrolls for the rest",
      async () => {
        const text = page.getByTestId("secret-revealed-text");
        const box = await text.evaluate((node) => ({
          height: node.clientHeight,
          content: node.scrollHeight,
        }));
        expect(box.height).toBeLessThanOrEqual(182);
        expect(box.content).toBeGreaterThan(box.height);
        await expect(page.getByTestId("secret-revealed-lines")).toHaveText(
          "Showing 8 of 42 lines. Scroll for the rest.",
        );
      },
    );
    await step("Choose Delete and type DATABASE_URL to confirm", async () => {
      await chooseAction(page, "Actions for DATABASE_URL", "Delete");
      await typeToConfirm(
        dialog(page, "Delete secret"),
        "DATABASE_URL",
        "Delete secret",
      );
    });
    await step("DATABASE_URL is gone, EXISTING_KEY stays", async () => {
      await expect(page.getByText("DATABASE_URL")).toHaveCount(0);
      await expect(page.getByText("EXISTING_KEY")).toBeVisible();
    });
  },
);

test(
  "Copy value copies without showing the value",
  {
    tag: "@secrets",
    annotation: about(
      "Copy value in a secret's row menu puts the value on the clipboard after the password check, never shows it on the page, and is audited like a reveal.",
    ),
  },
  async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const env = await app.make.environment({ name: "dev" });
    const value = await app.make.secret(env, "API_KEY");
    await confirmPasswordWhenAsked(page);
    await app.signIn(page);
    await step("Open the environment's secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(
        page.getByRole("button", { name: "Actions for API_KEY" }),
      ).toBeVisible();
    });
    await step("Choose Copy value for API_KEY", async () => {
      await chooseAction(page, "Actions for API_KEY", "Copy value");
    });
    await step("The clipboard holds the value", async () => {
      await expect
        .poll(() => page.evaluate(() => navigator.clipboard.readText()))
        .toBe(value);
    });
    await step("The value is nowhere on the page", async () => {
      await expect(page.getByText(value)).toHaveCount(0);
    });
    await step("The copy is audited as a reveal", async () => {
      const events = await auditEvents(app, {
        action: "secret.revealed",
        environment: env.id,
      });
      expect(events.length).toBeGreaterThan(0);
    });
  },
);

test(
  "history shows every version and rollback saves the old value as new",
  {
    tag: "@secrets",
    annotation: about(
      "With two versions saved, History lists both and rolling back to v1 stores its value as v3.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    const old = await app.make.secret(env, "API_KEY");
    await app.make.secret(env, "API_KEY");
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    await step("Open dev secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(
        page.getByRole("row", { name: /^Select API_KEY .* v2 / }),
      ).toBeVisible();
    });
    const history = dialog(page, "Secrets history");
    await step("Choose History on API_KEY", async () => {
      await chooseAction(page, "Actions for API_KEY", "History");
    });
    await step("Both versions are listed, v2 is current", async () => {
      await expect(history.getByText("Current version v2.")).toBeVisible();
      await expect(
        history.getByRole("row", { name: /^v2 current/ }),
      ).toBeVisible();
      await expect(history.getByRole("row", { name: /^v1 / })).toBeVisible();
    });
    await step("Click Reveal v1", async () => {
      await history.getByRole("button", { name: "Reveal v1" }).click();
      await expect(history.getByText(old)).toBeVisible();
    });
    await step("Click Roll back to v1 and confirm", async () => {
      await history.getByRole("button", { name: "Roll back to v1" }).click();
      const confirm = history.getByTestId("rollback-confirm");
      await expect(
        confirm.getByText("Save the value from v1 as a new version, v3?"),
      ).toBeVisible();
      await confirm.getByRole("button", { name: "Roll back to v1" }).click();
    });
    await step("v3 is current", async () => {
      await expect(history.getByText("Current version v3.")).toBeVisible();
      await expect(
        history.getByRole("row", { name: /^v3 current/ }),
      ).toBeVisible();
    });
    await step("Close history and reveal API_KEY", async () => {
      await history.getByRole("button", { name: "Close dialog" }).click();
      await expect(
        page.getByRole("row", { name: /^Select API_KEY .* v3 / }),
      ).toBeVisible();
      await page.getByRole("button", { name: "Reveal API_KEY" }).click();
    });
    await step("The value is v1's again", async () => {
      await expectRevealed(page, old);
    });
  },
);

test(
  "import a .env file through the review page",
  {
    tag: "@secrets",
    annotation: about(
      "Import parses a .env file in the browser, the review page lists its keys without values, Validate shows what changes, and Apply stores them.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    const dotenv = [
      "# from the old host",
      `IMPORTED_ONE=${app.value()}`,
      `IMPORTED_TWO="${app.value()}"`,
      "",
    ].join("\n");
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    await step("Open dev secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(page.getByText("EXISTING_KEY")).toBeVisible();
    });
    await step("Click Import and choose a .env file", async () => {
      await page.getByRole("button", { name: "Import", exact: true }).click();
      const chooser = page.waitForEvent("filechooser");
      await dialog(page, "Import .env secrets")
        .getByText("Choose a file")
        .click();
      await (
        await chooser
      ).setFiles({
        name: ".env",
        mimeType: "text/plain",
        buffer: Buffer.from(dotenv),
      });
    });
    await step("The review page lists both keys", async () => {
      await expect(page).toHaveURL(
        `/projects/${env.projectName}/${env.name}/import`,
      );
      await expect(
        page.getByRole("heading", { name: "Review import" }),
      ).toBeVisible();
      await expect(page.getByText("Keys (2)")).toBeVisible();
      await expect(page.getByText("IMPORTED_ONE")).toBeVisible();
      await expect(page.getByText("IMPORTED_TWO")).toBeVisible();
    });
    await step("Click Validate", async () => {
      await page.getByRole("button", { name: "Validate" }).click();
    });
    await step("Both keys would be added", async () => {
      await expect(page.getByText("Validate changes ok")).toBeVisible();
      await expect(page.getByText("added (2)")).toBeVisible();
    });
    await step("Click Apply import", async () => {
      await page.getByRole("button", { name: "Apply import" }).click();
    });
    await step("Secrets lists the imported keys", async () => {
      await expect(page).toHaveURL(
        new RegExp(`${secretsUrl(env)}(\\?imported=\\d+)?$`),
      );
      await expect(
        page.getByRole("row", { name: /^Select IMPORTED_ONE / }),
      ).toBeVisible();
      await expect(
        page.getByRole("row", { name: /^Select IMPORTED_TWO / }),
      ).toBeVisible();
      await expect(
        page.getByRole("row", { name: /^Select EXISTING_KEY / }),
      ).toBeVisible();
    });
  },
);

test(
  "compare two environments and copy a secret across",
  {
    tag: "@secrets",
    annotation: about(
      "Compare marks keys that prod lacks; Set with Match dev copies dev's value on the server, Set with Upload a file stores a file, and prod then has both.",
    ),
  },
  async ({ page }) => {
    const dev = await app.make.environment({ name: "dev" });
    const prod = await app.make.environment({
      project: { id: dev.projectId, name: dev.projectName },
      name: "prod",
    });
    const value = await app.make.secret(dev, "API_KEY");
    await app.make.secret(dev, "DEPLOY_KEY");
    const pem = `-----BEGIN PRIVATE KEY-----\n${app.value()}\n-----END PRIVATE KEY-----\n`;
    await app.make.secret(prod, "SHARED_KEY");
    await app.make.secret(dev, "SHARED_KEY");
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    await step("Open dev and click Compare", async () => {
      await page.goto(secretsUrl(dev));
      await page.getByRole("link", { name: "Compare" }).click();
      await expect(page).toHaveURL(`/projects/${dev.projectName}/dev/compare`);
    });
    await step("API_KEY and DEPLOY_KEY are missing in prod", async () => {
      await expect(
        page.getByRole("heading", {
          name: "Compare dev with other environments",
        }),
      ).toBeVisible();
      await expect(page.getByText("2 missing in prod")).toBeVisible();
      await expect(
        page.getByRole("button", { name: "Set API_KEY in prod" }),
      ).toBeVisible();
    });
    await step("Click Set API_KEY in prod and match dev", async () => {
      await page.getByRole("button", { name: "Set API_KEY in prod" }).click();
      const fill = dialog(page, "Set API_KEY in prod");
      await fill.getByText("Match dev").click();
      await fill.getByRole("button", { name: "Save" }).click();
      await expect(fill).toBeHidden();
    });
    await step("Only DEPLOY_KEY is still missing in prod", async () => {
      await expect(page.getByText("1 missing in prod")).toBeVisible();
      await expect(
        page.getByRole("button", { name: "Set API_KEY in prod" }),
      ).toHaveCount(0);
    });
    await step("Click Set DEPLOY_KEY in prod and upload a file", async () => {
      await page
        .getByRole("button", { name: "Set DEPLOY_KEY in prod" })
        .click();
      const fill = dialog(page, "Set DEPLOY_KEY in prod");
      await fill.getByText("Upload a file").click();
      await fill.getByTestId("secret-file-input").setInputFiles({
        name: "deploy.pem",
        mimeType: "application/x-pem-file",
        buffer: Buffer.from(pem),
      });
      await expect(fill.getByTestId("secret-file-note")).toHaveText(
        "Text file. Stored exactly as it is.",
      );
      await fill.getByRole("button", { name: "Save" }).click();
      await expect(fill).toBeHidden();
    });
    await step("Nothing is missing in prod any more", async () => {
      await expect(page.getByText("0 missing in prod")).toBeVisible();
    });
    await step("Open prod secrets and reveal API_KEY", async () => {
      await page.goto(secretsUrl(prod));
      await page.getByRole("button", { name: "Reveal API_KEY" }).click();
    });
    await step("prod has dev's value", async () => {
      await expectRevealed(page, value);
    });
    await step("DEPLOY_KEY in prod is the uploaded file", async () => {
      await expect(
        page
          .locator('[data-testid="secret-row"][data-key="DEPLOY_KEY"]')
          .getByTestId("secret-file-chip"),
      ).toContainText("deploy.pem");
      const saved = await downloadFrom(page, "DEPLOY_KEY");
      expect(saved.name).toBe("deploy.pem");
      expect(saved.bytes.toString()).toBe(pem);
    });
  },
);

/** Picks Download file in a row's menu and returns what the browser saved. */
async function downloadFrom(
  page: Page,
  key: string,
): Promise<{ name: string; bytes: Buffer }> {
  const download = page.waitForEvent("download");
  await chooseAction(page, `Actions for ${key}`, "Download file");
  const file = await download;
  return {
    name: file.suggestedFilename(),
    bytes: await readFile(await file.path()),
  };
}

test(
  "upload a keystore and a certificate, then get the same files back",
  {
    tag: "@secrets",
    annotation: about(
      "Add secret takes an uploaded file: a binary file is stored as base64 and a text file as it is, and the key is suggested from the filename. The table shows a file chip, Reveal shows a text file inside its own row, Download file gives back the original bytes, Updated shows a version and a short time, and the Editor view leaves file secrets out.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    const keystore = Buffer.from(Array.from({ length: 256 }, (_, i) => i));
    const pem = `-----BEGIN CERTIFICATE-----\r\n${app.value()}\r\n-----END CERTIFICATE-----\n`;
    const row = (key: string) =>
      page.locator(`[data-testid="secret-row"][data-key="${key}"]`);
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    await step("Open dev secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(page.getByText("EXISTING_KEY")).toBeVisible();
    });
    const add = dialog(page, "Add secret");
    await step(
      "Click Add secret, choose File and upload release.jks",
      async () => {
        await page.getByRole("button", { name: "Add secret" }).click();
        await expect(add.getByRole("radio", { name: "Text" })).toBeChecked();
        await add.getByText("File", { exact: true }).click();
        await expect(add.getByRole("radio", { name: "File" })).toBeChecked();
        await expect(add.getByTestId("secret-file-drop")).toContainText(
          "Drop a file here",
        );
        await add.getByTestId("secret-file-input").setInputFiles({
          name: "release.jks",
          mimeType: "application/octet-stream",
          buffer: keystore,
        });
      },
    );
    await step(
      "The key is suggested and the file is marked binary",
      async () => {
        await expect(add.getByLabel("Key")).toHaveValue("RELEASE_JKS");
        await expect(add.getByTestId("secret-file-note")).toHaveText(
          "Binary file. Stored as base64 text; your app or script decodes it.",
        );
      },
    );
    await step("Save it", async () => {
      await add.getByRole("button", { name: "Save secret" }).click();
      await expect(add).toBeHidden();
    });
    await step("The row shows a file chip, and no Reveal", async () => {
      const chip = row("RELEASE_JKS").getByTestId("secret-file-chip");
      await expect(chip).toContainText("release.jks");
      await expect(chip).toContainText("256 B");
      await expect(chip).toContainText("base64");
      await expect(
        page.getByRole("button", { name: "Reveal RELEASE_JKS" }),
      ).toHaveCount(0);
    });
    await step(
      "Clicking the chip says a binary file stays hidden",
      async () => {
        await row("RELEASE_JKS").getByTestId("secret-binary-chip").click();
        await expect(
          row("RELEASE_JKS").getByTestId("secret-binary-tooltip"),
        ).toHaveText(
          "Binary (base64) files can't be revealed. Download the file instead.",
        );
        await expect(page.getByTestId("secret-revealed-value")).toHaveCount(0);
      },
    );
    await step("Download file gives back the keystore", async () => {
      const saved = await downloadFrom(page, "RELEASE_JKS");
      expect(saved.name).toBe("release.jks");
      expect(saved.bytes.toString("hex")).toBe(keystore.toString("hex"));
    });

    await step("Add TLS_CERT from server.pem", async () => {
      await page.getByRole("button", { name: "Add secret" }).click();
      await add.getByLabel("Key").fill("TLS_CERT");
      await add.getByText("File", { exact: true }).click();
      await add.getByTestId("secret-file-input").setInputFiles({
        name: "server.pem",
        mimeType: "application/x-pem-file",
        buffer: Buffer.from(pem),
      });
      // A key that was typed is kept.
      await expect(add.getByLabel("Key")).toHaveValue("TLS_CERT");
      await expect(add.getByTestId("secret-file-note")).toHaveText(
        "Text file. Stored exactly as it is.",
      );
      await add.getByRole("button", { name: "Save secret" }).click();
      await expect(add).toBeHidden();
    });
    await step("Click Reveal on TLS_CERT", async () => {
      await expect(
        row("TLS_CERT").getByTestId("secret-file-chip"),
      ).toContainText("server.pem");
      await page.getByRole("button", { name: "Reveal TLS_CERT" }).click();
    });
    await step(
      "The file shows inside its own row, with no extra row",
      async () => {
        await expect(
          row("TLS_CERT").getByTestId("secret-revealed-value"),
        ).toContainText("-----BEGIN CERTIFICATE-----");
        await expect(page.getByTestId("secret-row")).toHaveCount(3);
        await expect(page.getByRole("table").getByRole("row")).toHaveCount(4);
      },
    );
    await step("Download file gives back the certificate", async () => {
      const saved = await downloadFrom(page, "TLS_CERT");
      expect(saved.name).toBe("server.pem");
      expect(saved.bytes.toString("utf8")).toBe(pem);
    });
    await step(
      "Updated shows v1 and a short time, with the full date",
      async () => {
        const updated = row("TLS_CERT").getByTestId("secret-updated");
        await expect(updated).toHaveText(/^(now|\d+m)$/);
        await expect(updated).toHaveAttribute("title", /\d{4}/);
        await expect(row("TLS_CERT")).toContainText("v1");
      },
    );

    await step("Switch to the Editor view", async () => {
      await page.getByRole("radio", { name: "Editor" }).click();
    });
    await step("File secrets are left out, with a note", async () => {
      const note = page.getByTestId("env-editor-hidden-files");
      await expect(note).toContainText("File secrets can't be edited here");
      await expect(note).toContainText(
        "RELEASE_JKS and TLS_CERT are left out and stay as they are when you save.",
      );
      const editor = page.getByRole("textbox", { name: "Edit .env content" });
      await expect(editor).toHaveValue(/EXISTING_KEY=/);
      await expect(editor).not.toHaveValue(/TLS_CERT|RELEASE_JKS/);
    });

    await step("Back in Table, an empty file is refused", async () => {
      await page.getByRole("radio", { name: "Table" }).click();
      await page.getByRole("button", { name: "Add secret" }).click();
      await add.getByText("File", { exact: true }).click();
      await add.getByTestId("secret-file-input").setInputFiles({
        name: "empty.pem",
        mimeType: "application/x-pem-file",
        buffer: Buffer.alloc(0),
      });
      await expect(add.getByTestId("secret-file-error")).toHaveText(
        "empty.pem is empty.",
      );
    });
    await step("The uploads were audited without their content", async () => {
      const events = await auditEvents(app, {
        action: "secret.created",
        environment: env.id,
      });
      const text = JSON.stringify(events);
      expect(text).toContain("server.pem");
      expect(text).not.toContain("BEGIN CERTIFICATE");
    });
  },
);

test(
  "the .env editor grows with its text, takes another height and remembers it",
  {
    tag: "@secrets",
    annotation: about(
      "The Editor view starts short and grows with its text until it reaches the end of the window, then scrolls inside. Save slides the summary in above it. The bar under it changes its height, a double-click fits it to the text again, and Wrap lines turns wrapping off. The browser remembers both.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    await page.setViewportSize({ width: 1280, height: 900 });
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);
    const editor = page.getByRole("textbox", { name: "Edit .env content" });
    const area = page.getByTestId("env-editor-area");
    const bar = page.getByRole("separator", { name: "Editor height" });
    const areaHeight = async () => (await area.boundingBox())!.height;
    /** How far the page itself scrolls. */
    const pageOverflow = () =>
      page.evaluate(() => {
        const root = document.documentElement;
        return root.scrollHeight - root.clientHeight;
      });
    const openEditor = async () => {
      await page.goto(secretsUrl(env));
      await page.getByRole("radio", { name: "Editor" }).click();
      await expect(editor).toHaveValue(/EXISTING_KEY=/);
    };

    await step("Open the Editor view: one line, so it is short", async () => {
      await openEditor();
      expect(await areaHeight()).toBe(192);
    });
    await step("Twenty lines: it grows until they all show", async () => {
      const lines = Array.from({ length: 20 }, (_, n) => `KEY_${n}=value`);
      await editor.fill(lines.join("\n"));
      const grown = await area.evaluate((element) => ({
        height: element.clientHeight,
        text: element.scrollHeight,
      }));
      expect(grown.height).toBeGreaterThan(192);
      expect(grown.height).toBe(grown.text);
    });
    await step("Save: the summary slides in above the editor", async () => {
      const top = async () =>
        (await page.getByTestId("env-editor").boundingBox())!.y;
      const before = await top();
      // Leaves a mark when the summary's wrapper starts to slide.
      await page.evaluate(() => {
        new MutationObserver((changes) => {
          for (const { target } of changes)
            if (
              target instanceof HTMLElement &&
              target.dataset.expanding !== undefined &&
              target.querySelector('[data-testid="env-editor-diff"]')
            )
              document.body.dataset.summarySlid = "";
        }).observe(document.body, {
          subtree: true,
          attributeFilter: ["data-expanding"],
        });
      });
      await page.getByRole("button", { name: "Save" }).click();
      await expect(page.getByTestId("env-editor-diff")).toBeVisible();
      await expect(
        page.locator("body"),
        "the summary should slide open",
      ).toHaveAttribute("data-summary-slid");
      await expect(page.locator("[data-expanding]")).toHaveCount(0);
      const summary = (await page
        .getByTestId("env-editor-diff")
        .boundingBox())!;
      expect(summary.y).toBeCloseTo(before, 0);
      expect(await top()).toBeGreaterThan(summary.y + summary.height);
      await page.getByRole("button", { name: "Back to editing" }).click();
      await expect.poll(top).toBe(before);
    });
    await step("A long file scrolls inside the editor", async () => {
      const lines = Array.from({ length: 200 }, (_, n) => `KEY_${n}=value`);
      await editor.fill(`${lines.join("\n")}\nLONG=${"0123456789".repeat(40)}`);
      expect(await pageOverflow()).toBe(0);
      const editorBox = (await page.getByTestId("env-editor").boundingBox())!;
      // 24px of page padding under it.
      expect(Math.round(editorBox.y + editorBox.height)).toBe(900 - 24);
    });
    await step(
      "In a low window it shrinks to 192px, keeps its bar and the page scrolls",
      async () => {
        await page.setViewportSize({ width: 1280, height: 360 });
        await expect.poll(areaHeight).toBe(192);
        expect(await pageOverflow()).toBeGreaterThan(0);
        const frame = (await page.getByTestId("env-editor").boundingBox())!;
        const barBox = (await bar.boundingBox())!;
        expect(barBox.y + barBox.height).toBeLessThan(frame.y + frame.height);
        await page.setViewportSize({ width: 1280, height: 900 });
      },
    );
    const full = await areaHeight();
    await step("Drag the bar up by 200px", async () => {
      const box = (await bar.boundingBox())!;
      const x = box.x + box.width / 2;
      const y = box.y + box.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x, y - 200, { steps: 5 });
      await page.mouse.up();
      expect(await areaHeight()).toBeCloseTo(full - 200, 0);
    });
    await step("The whole editor gets shorter with it", async () => {
      const editorBox = (await page.getByTestId("env-editor").boundingBox())!;
      expect(Math.round(editorBox.y + editorBox.height)).toBe(900 - 24 - 200);
    });
    await step(
      "Turn Wrap lines off: a long line runs off the side",
      async () => {
        const sideways = () =>
          area.evaluate((element) => element.scrollWidth - element.clientWidth);
        expect(await sideways()).toBe(0);
        await page.getByRole("button", { name: "Wrap lines" }).click();
        expect(await sideways()).toBeGreaterThan(0);
      },
    );
    await step("Reload: the height and Wrap lines are remembered", async () => {
      page.once("dialog", (leave) => void leave.accept());
      await openEditor();
      expect(await areaHeight()).toBeCloseTo(full - 200, 0);
      await expect(
        page.getByRole("button", { name: "Wrap lines" }),
      ).toHaveAttribute("aria-pressed", "false");
    });
    await step("Double-click the bar: it fits its text again", async () => {
      await bar.dblclick();
      expect(await areaHeight()).toBe(192);
    });
  },
);

test(
  "the .env editor shows its answers in a tall editor and in a low window",
  {
    tag: "@secrets",
    annotation: about(
      "Saving with the keyboard from the end of a tall editor brings the summary into view and gives it the focus, and Back to editing puts the focus back in the text. In a low window the page grows for the list of problems, so none of it is cut off inside the editor.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    await page.setViewportSize({ width: 1280, height: 900 });
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);
    const editor = page.getByRole("textbox", { name: "Edit .env content" });
    const summary = page.getByRole("region", { name: "Summary of changes" });
    const bar = page.getByRole("separator", { name: "Editor height" });
    const lines = Array.from({ length: 200 }, (_, n) => `KEY_${n}=value`);

    await step("Open a 1400px tall editor and go to its end", async () => {
      await page.goto(secretsUrl(env));
      await page.evaluate(() =>
        localStorage.setItem("dopbase.editor", '{"wrap":true,"height":1400}'),
      );
      await page.reload();
      await page.getByRole("radio", { name: "Editor" }).click();
      await editor.fill(lines.join("\n"));
      await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
      expect(await page.evaluate(() => window.scrollY)).toBeGreaterThan(400);
    });
    await step(
      "Ctrl+S: the summary is on screen and has the focus",
      async () => {
        await page.keyboard.press("ControlOrMeta+s");
        await expect(summary).toBeFocused();
        // Checked again once it has finished sliding open.
        await expect(page.locator("[data-expanding]")).toHaveCount(0);
        const box = (await summary.boundingBox())!;
        expect(box.y).toBeGreaterThanOrEqual(0);
        expect(box.y).toBeLessThan(900);
      },
    );
    await step("Back to editing: the text has the focus again", async () => {
      await summary.getByRole("button", { name: "Back to editing" }).click();
      await expect(editor).toBeFocused();
    });
    /** Drags the bar up by 200px, from `below` px under its visible part. */
    const dragUp = async (below: number) => {
      const box = (await bar.boundingBox())!;
      const x = box.x + box.width / 2;
      const y = box.y + box.height + below;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x, y - 200, { steps: 5 });
      const moved = (await bar.boundingBox())!.y - box.y;
      await page.mouse.up();
      return moved;
    };
    await step(
      "Drag the bar at the end of the page: it stays with the pointer",
      async () => {
        await page.evaluate(() =>
          window.scrollTo(0, document.body.scrollHeight),
        );
        expect(Math.abs((await dragUp(-5)) + 200)).toBeLessThan(3);
      },
    );
    await step("A press 6px under the bar drags it too", async () => {
      expect(Math.abs((await dragUp(6)) + 200)).toBeLessThan(3);
    });
    await step(
      "Eight problems in a 600px window: the page grows for them",
      async () => {
        await bar.dblclick();
        await page.setViewportSize({ width: 1280, height: 600 });
        const broken = Array.from({ length: 8 }, (_, n) => `broken ${n}`);
        await editor.fill([...lines, ...broken].join("\n"));
        await expect(page.getByTestId("env-editor-issues")).toContainText(
          "Line 208",
        );
        await expect(page.locator("[data-expanding]")).toHaveCount(0);
        const frame = await page
          .getByTestId("env-editor")
          .evaluate((element) => ({
            shown: element.clientHeight,
            content: element.scrollHeight,
            bottom: element.getBoundingClientRect().bottom + window.scrollY,
            page: document.documentElement.scrollHeight,
          }));
        expect(frame.shown).toBe(frame.content);
        expect(frame.page).toBeGreaterThan(600);
        // 24px of page padding under it.
        expect(Math.round(frame.page - frame.bottom)).toBe(24);
      },
    );
  },
);

for (const [count, text] of [
  [24, "the text it waits for"],
  [60, "the window when the text is longer"],
] as const)
  test(
    `the .env editor's placeholder is about as tall as ${text}`,
    {
      tag: "@secrets",
      annotation: about(
        "While the secrets of a big environment load, the placeholder already has about the height the editor takes, so the page doesn't jump. Like the editor, it stops at the end of the window.",
      ),
    },
    async ({ page }) => {
      const env = await app.make.environment();
      await Promise.all(
        Array.from({ length: count }, (_, n) =>
          app.make.secret(env, `KEY_${n}`),
        ),
      );
      await page.setViewportSize({ width: 1280, height: 900 });
      await app.signIn(page);
      await confirmPasswordWhenAsked(page);
      const editor = page.getByTestId("env-editor");
      let load = () => {};
      const held = new Promise<void>((resolve) => (load = resolve));
      await page.route(/\/secrets\/export/, async (route) => {
        await held;
        await route.continue();
      });

      let waiting = 0;
      await step("Open the Editor view while the values load", async () => {
        await page.goto(secretsUrl(env));
        await expect(page.getByTestId("secret-row")).toHaveCount(count);
        await page.getByRole("radio", { name: "Editor" }).click();
        const placeholder = page.getByTestId("env-editor-skeleton");
        const box = (await placeholder.boundingBox())!;
        waiting = box.height;
        expect(box.y + box.height).toBeLessThanOrEqual(900);
        expect(waiting).toBeGreaterThan(400);
      });
      await step(
        "The editor takes the same height, within a line",
        async () => {
          load();
          await expect(editor).toBeVisible();
          const loaded = (await editor.boundingBox())!.height;
          expect(Math.abs(loaded - waiting)).toBeLessThan(20);
        },
      );
    },
  );

test(
  "open a long key's name, copy it, or copy the names of the picked keys",
  {
    tag: "@secrets",
    annotation: about(
      "A long key is cut with an ellipsis until it's clicked, then shows in full. Only one thing opens at a time, so revealing a value folds the name back. The copy icon next to a key copies the exact name. Ticking rows shows a bar that copies just their names, one per line, and Select all only picks the keys the filter shows.",
    ),
  },
  async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    const longKey = "THIS_IS_PAYMENT_SECRETS_LONG_ITS_NOT_FIT_ON_TABLE_WIDTH";
    const env = await app.make.environment();
    for (const key of ["DATABASE_URL", "REDIS_URL", "STRIPE_KEY", longKey]) {
      await app.make.secret(env, key);
    }
    const clipboard = () => page.evaluate(() => navigator.clipboard.readText());
    const row = (key: string) =>
      page.locator(`[data-testid="secret-row"][data-key="${key}"]`);
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    await step("Open dev secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(row(longKey)).toBeVisible();
    });
    const name = () => row(longKey).getByTestId("secret-key");
    // One line of the key is 22px tall.
    const lines = async () =>
      Math.round(((await name().boundingBox())?.height ?? 0) / 22);
    await step("The long key is cut to one line", async () => {
      await expect(name()).toHaveAttribute("aria-expanded", "false");
      expect(await lines()).toBe(1);
    });
    await step("Click the key name", async () => {
      await name().click();
    });
    await step("The full name shows over more than one line", async () => {
      await expect(name()).toHaveAttribute("aria-expanded", "true");
      await expect(name()).toHaveText(longKey);
      expect(await lines()).toBeGreaterThan(1);
    });
    await step("Reveal DATABASE_URL", async () => {
      await page.getByRole("button", { name: "Reveal DATABASE_URL" }).click();
    });
    await step("The value shows and the long key folds back", async () => {
      await expect(page.getByTestId("secret-revealed-value")).toBeVisible();
      await expect(name()).toHaveAttribute("aria-expanded", "false");
    });
    await step("Opening the long key again hides the value", async () => {
      await name().click();
      await expect(name()).toHaveAttribute("aria-expanded", "true");
      await expect(page.getByTestId("secret-revealed-value")).toBeHidden();
    });
    await step("Click the copy icon next to it", async () => {
      await row(longKey)
        .getByRole("button", { name: `Copy key ${longKey}` })
        .click();
    });
    await step("The exact name is on the clipboard", async () => {
      await expect(
        row(longKey).getByRole("button", { name: `Copied ${longKey}` }),
      ).toBeVisible();
      expect(await clipboard()).toBe(longKey);
    });
    await step("Tick STRIPE_KEY and DATABASE_URL", async () => {
      await setCheckbox(
        row("STRIPE_KEY").getByLabel("Select STRIPE_KEY"),
        true,
      );
      await setCheckbox(
        row("DATABASE_URL").getByLabel("Select DATABASE_URL"),
        true,
      );
      await expect(page.getByTestId("secrets-selection")).toContainText(
        "2 selected",
      );
    });
    await step("Click Copy names", async () => {
      await page.getByRole("button", { name: "Copy names" }).click();
    });
    await step("Both names are copied, one per line", async () => {
      await expect(page.getByTestId("secrets-selection")).toContainText(
        "Copied 2 key names",
      );
      expect(await clipboard()).toBe("DATABASE_URL\nSTRIPE_KEY");
    });
    await step("Clear, filter by _URL and select every key shown", async () => {
      await page.getByRole("button", { name: "Clear", exact: true }).click();
      await expect(page.getByTestId("secrets-selection")).toBeHidden();
      await page.getByPlaceholder("Filter keys").fill("_URL");
      await setCheckbox(page.getByLabel("Select every key shown"), true);
      await expect(page.getByTestId("secrets-selection")).toContainText(
        "2 selected",
      );
    });
    await step("Copy names copies only the filtered keys", async () => {
      await page.getByRole("button", { name: "Copy names" }).click();
      await expect(page.getByTestId("secrets-selection")).toContainText(
        "Copied 2 key names",
      );
      expect(await clipboard()).toBe("DATABASE_URL\nREDIS_URL");
    });
  },
);

test(
  "without secret references the Value box and Export have no reference helpers",
  {
    tag: "@secrets",
    annotation: about(
      "References are off by default: typing ${ in Value offers nothing, a revealed ${KEY} has no Show references switch, and the Export dialog has no Keep references box.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "DB_USER");
    await app.api.must("PUT", `/environments/${env.id}/secrets/DB_URL`, {
      value: "pgsql://${DB_USER}@db",
    });
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);
    await step("Open dev secrets and click Add secret", async () => {
      await page.goto(secretsUrl(env));
      await page.getByRole("button", { name: "Add secret" }).click();
    });
    await step("Type ${ in Value: no list opens", async () => {
      const add = dialog(page, "Add secret");
      const value = add.getByRole("textbox", { name: "Value" });
      await value.click();
      await value.pressSequentially("${DB_");
      await expect(page.getByRole("listbox")).toHaveCount(0);
      await expect(add.getByTestId("reference-hint")).toHaveCount(0);
      await add.getByRole("button", { name: "Cancel" }).click();
    });
    await step("Reveal DB_URL: as written, with no switch", async () => {
      await page.getByRole("button", { name: "Reveal DB_URL" }).click();
      await expect(page.getByTestId("secret-revealed-text")).toHaveText(
        "pgsql://${DB_USER}@db",
      );
      await expect(page.getByTestId("secret-show-references")).toHaveCount(0);
    });
    await step("Click Export: there is no Keep references box", async () => {
      await page.getByRole("button", { name: "Export" }).click();
      await expect(
        dialog(page, "Export secrets").getByText("Keep references"),
      ).toHaveCount(0);
    });
  },
);

test(
  "generate a value and generate a new one",
  {
    tag: "@secrets",
    annotation: about(
      "Add secret with Text, then Generate, stores a value the server makes and shows none of it until Reveal. Hex gives 64 characters of 0–9 and a–f. Edit value with Generate stores a different value as v2, and the audit log records the kind but no value.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);
    const hex = /^[0-9a-f]{64}$/;
    const revealedText = page.getByTestId("secret-revealed-text");
    let first = "";

    await step("Open dev secrets", async () => {
      await page.goto(secretsUrl(env));
      await expect(page.getByText("EXISTING_KEY")).toBeVisible();
    });
    await step("Add WEBHOOK_SECRET with Generate and Hex", async () => {
      await page.getByRole("button", { name: "Add secret" }).click();
      const add = dialog(page, "Add secret");
      await add.getByLabel("Key").fill("WEBHOOK_SECRET");
      await add.getByRole("radio", { name: "Generate" }).click();
      await add
        .getByLabel("Kind")
        .selectOption({ label: "Hex · 0–9 and a–f, 64 characters" });
      await add.getByRole("button", { name: "Generate and save" }).click();
      await expect(add).toBeHidden();
    });
    await step("WEBHOOK_SECRET is v1 and no value is shown", async () => {
      await expect(
        page.getByRole("row", { name: /^Select WEBHOOK_SECRET .* v1 / }),
      ).toBeVisible();
      await expect(revealedText).toHaveCount(0);
    });
    await step("Reveal shows 64 hex characters", async () => {
      await page.getByRole("button", { name: "Reveal WEBHOOK_SECRET" }).click();
      await expect(revealedText).toHaveText(hex);
      first = (await revealedText.textContent()) ?? "";
    });
    await step("Edit value with Generate stores a new value", async () => {
      await chooseAction(page, "Actions for WEBHOOK_SECRET", "Edit value");
      const edit = dialog(page, "Update secret");
      await edit.getByRole("radio", { name: "Generate" }).click();
      await edit
        .getByLabel("Kind")
        .selectOption({ label: "Hex · 0–9 and a–f, 64 characters" });
      await edit.getByRole("button", { name: "Generate new value" }).click();
      await expect(edit).toBeHidden();
      await expect(
        page.getByRole("row", { name: /^Select WEBHOOK_SECRET .* v2 / }),
      ).toBeVisible();
    });
    await step("Reveal shows a different hex value", async () => {
      await expect(revealedText).toHaveCount(0);
      await page.getByRole("button", { name: "Reveal WEBHOOK_SECRET" }).click();
      await expect(revealedText).toHaveText(hex);
      expect(await revealedText.textContent()).not.toBe(first);
    });
    await step("The audit log records the kind and no value", async () => {
      const events = await auditEvents(app, {
        action: "secret.updated",
        environment: env.id,
      });
      expect(events[0].metadata.generated).toEqual({
        format: "hex",
        bytes: 32,
      });
      expect(JSON.stringify(events)).not.toContain(first);
    });
  },
);

test(
  "Tab stays inside a sheet or dialog, and closing returns to what opened it",
  {
    tag: "@secrets",
    annotation: about(
      "Tab and Shift+Tab go around inside the Generate sheet and the Edit dialog and never reach the page behind. Escape returns the focus to the Generate button, or to the actions button of the row.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);

    /** Tabs both ways, more often than the box has controls. */
    const tabAround = async (box: Locator) => {
      const inside = box.locator(":focus");
      for (const key of ["Tab", "Shift+Tab"])
        for (let press = 0; press < 25; press++) {
          await page.keyboard.press(key);
          await expect(inside, `${key} ${press + 1}`).toHaveCount(1);
        }
    };

    await step("Tab goes around in the Generate sheet", async () => {
      await page.goto(secretsUrl(env));
      await page.getByRole("radio", { name: "Editor" }).click();
      await page.getByRole("button", { name: "Generate" }).click();
      const sheet = dialog(page, "Generate a value");
      await expect(sheet).toBeFocused();
      await tabAround(sheet);
    });
    await step("Escape returns to the Generate button", async () => {
      await page.keyboard.press("Escape");
      await expect(
        page.getByRole("button", { name: "Generate" }),
      ).toBeFocused();
    });
    await step("Tab goes around in the Edit dialog", async () => {
      await page.getByRole("radio", { name: "Table" }).click();
      await chooseAction(page, "Actions for EXISTING_KEY", "Edit value");
      const edit = dialog(page, "Update secret");
      await expect(edit).toBeFocused();
      await tabAround(edit);
    });
    await step("Escape returns to the row's actions button", async () => {
      await page.keyboard.press("Escape");
      await expect(
        page.getByRole("button", { name: "Actions for EXISTING_KEY" }),
      ).toBeFocused();
    });
  },
);

test(
  "generate a password in the .env editor and save it",
  {
    tag: "@secrets",
    annotation: about(
      "Generate in the Editor view makes a password in the browser. Before a line is picked it can only be copied. Insert puts it at the caret and undo takes it out, a length under 16 is refused, and after Save and Apply changes, Reveal shows the same value.",
    ),
  },
  async ({ page }) => {
    const env = await app.make.environment();
    await app.make.secret(env, "EXISTING_KEY");
    await app.signIn(page);
    await confirmPasswordWhenAsked(page);
    const editor = page.getByRole("textbox", { name: "Edit .env content" });
    const sheet = dialog(page, "Generate a value");
    const value = sheet.getByTestId("generator-value");
    let draft = "";
    let password = "";

    await step("Open the Editor view and click Generate", async () => {
      await page.goto(secretsUrl(env));
      await page.getByRole("radio", { name: "Editor" }).click();
      await expect(editor).toHaveValue(/EXISTING_KEY=/);
      await page.getByRole("button", { name: "Generate" }).click();
    });
    await step("No line is picked yet: Insert is off, Copy works", async () => {
      await expect(value).toHaveText(/^\S{32}$/);
      await expect(sheet.getByTestId("generator-insert")).toBeDisabled();
      await expect(sheet.getByTestId("generator-copy")).toBeEnabled();
      await sheet.getByRole("button", { name: "Close" }).click();
    });
    await step("Add SMTP_PASSWORD= on line 2 and click Generate", async () => {
      draft = `${(await editor.inputValue()).trimEnd()}\nSMTP_PASSWORD=`;
      await editor.fill(draft);
      await page.getByRole("button", { name: "Generate" }).click();
    });
    await step("A length of 8 is refused, 40 makes a password", async () => {
      await sheet.getByLabel("Length").fill("8");
      await expect(value).toHaveText("");
      await expect(sheet.getByTestId("generator-insert")).toBeDisabled();
      await sheet.getByLabel("Length").fill("40");
      await expect(value).toHaveText(/^\S{40}$/);
      password = (await value.textContent()) ?? "";
      app.secrets.add(password);
    });
    await step("Insert at line 2", async () => {
      await sheet.getByRole("button", { name: "Insert at line 2" }).click();
      await expect(sheet).toBeHidden();
      await expect(editor).toHaveValue(`${draft}${password}`);
      await expect(editor).toBeFocused();
    });
    await step("Undo takes the password out, redo puts it back", async () => {
      await editor.press("ControlOrMeta+z");
      await expect(editor).toHaveValue(draft);
      await editor.press("ControlOrMeta+Shift+z");
      await expect(editor).toHaveValue(`${draft}${password}`);
    });
    await step("Save and apply the changes", async () => {
      await page.getByRole("button", { name: "Save", exact: true }).click();
      await page.getByRole("button", { name: "Apply changes" }).click();
      await expect(page.getByTestId("env-editor-diff")).toBeHidden();
    });
    await step("Back in the table, Reveal shows the same value", async () => {
      await page.getByRole("radio", { name: "Table" }).click();
      await page.getByRole("button", { name: "Reveal SMTP_PASSWORD" }).click();
      await expectRevealed(page, password);
    });
  },
);
