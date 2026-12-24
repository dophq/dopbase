import { existsSync } from "node:fs";
import { readFile, realpath, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { printVar, tempDir } from "../harness/helpers.ts";
import {
  ROOT,
  about,
  expect,
  step,
  test,
  useServer,
} from "../harness/index.ts";
import { pty } from "../harness/terminal.ts";
import { injected, writeTemp } from "./support.ts";

const app = useServer();

test(
  "init creates a project, an environment and secrets from a .env file",
  {
    tag: "@init",
    annotation: about(
      "`init <project>/<env> --from .env` creates both and imports every line; `run` then sees the values.",
    ),
  },
  async () => {
    const project = app.uniq("shop");
    const apiKey = app.value();
    const dbUrl = app.value();
    const file = await writeTemp(
      app,
      ".env",
      `# shop settings\nAPI_KEY=${apiKey}\nDATABASE_URL=${dbUrl}\n`,
    );
    const result = await step(
      `dopbase --json init ${project}/dev --from .env`,
      async () =>
        app.cli(["--json", "init", `${project}/dev`, "--from", file]).json(),
    );
    await step(
      "It creates the project and environment with 2 secrets",
      async () => {
        expect(result.project.name).toBe(project);
        expect(result.environmentId).toMatch(/^env_/);
        expect(result.secretCount).toBe(2);
      },
    );
    await step("secret list shows both keys", async () => {
      const keys = await app
        .cli(["--json", "secret", "list", `${project}/dev`])
        .json<any[]>();
      expect(keys.map((s) => s.key).sort()).toEqual([
        "API_KEY",
        "DATABASE_URL",
      ]);
    });
    await step("dopbase run sees the imported values", async () => {
      expect(await injected(app, `${project}/dev`, "API_KEY")).toBe(apiKey);
      expect(await injected(app, `${project}/dev`, "DATABASE_URL")).toBe(dbUrl);
    });

    const other = app.uniq("blog");
    const yaml = await writeTemp(
      app,
      "secrets.yaml",
      `TOKEN: ${app.value()}\n`,
    );
    const human = await step(
      `dopbase init ${other}/prod --from secrets.yaml`,
      async () => app.cli(["init", `${other}/prod`, "--from", yaml]).stdout(),
    );
    await step("It says Initialized and counts 1 secret", async () => {
      expect(human).toContain(`Initialized ${other}/prod.`);
      expect(human).toMatch(/Secrets:\s+1/);
    });
  },
);

test(
  "init links the folder it runs in, and commands there use that environment",
  {
    tag: "@init",
    annotation: about(
      "`init` writes dopbase.json with the server, project and environment into the folder it runs in. `secret list` and `run` there need no environment, and `run` names the file it came from.",
    ),
  },
  async () => {
    const project = app.uniq("shop");
    const apiKey = app.value();
    const repo = await tempDir(app, "repo");
    const file = await writeTemp(app, ".env", `API_KEY=${apiKey}\n`);
    await step(
      `dopbase init ${project}/dev --from .env, in the repo`,
      async () =>
        app.cli(["init", `${project}/dev`, "--from", file], { cwd: repo }).ok(),
    );
    await step(
      "dopbase.json names the server, project and environment",
      async () => {
        const linked = JSON.parse(
          await readFile(join(repo, "dopbase.json"), "utf8"),
        );
        expect(linked).toMatchObject({
          server: app.server.url,
          project,
          environment: "dev",
        });
      },
    );
    await step("secret list there needs no environment", async () => {
      const keys = await app
        .cli(["--json", "secret", "list"], { cwd: repo })
        .json<any[]>();
      expect(keys.map((s) => s.key)).toEqual(["API_KEY"]);
    });
    await step(
      "run there injects the value and names dopbase.json",
      async () => {
        const result = await app
          .cli(["run", "--", ...printVar("API_KEY")], { cwd: repo })
          .ok();
        expect(result.stdout).toBe(apiKey);
        expect(result.stderr).toContain(`${project}/dev`);
        expect(result.stderr).toMatch(/from \S*dopbase\.json/);
      },
    );
  },
);

test(
  "init --from into an existing project is refused and changes nothing",
  {
    tag: "@init",
    annotation: about(
      "`init --from` only creates new projects: with a project that exists it fails with PROJECT_ALREADY_EXISTS and adds no environment or secret. `env create` plus `import` cover that case.",
    ),
  },
  async () => {
    const existing = await app.make.environment({ name: "dev" });
    const file = await writeTemp(app, ".env", `API_KEY=${app.value()}\n`);
    const ref = `${existing.projectName}/staging`;
    const result = await step(`dopbase init ${ref} --from .env`, async () =>
      app.cli(["init", ref, "--from", file]).fails(1),
    );
    await step("It says a project with this name already exists", async () => {
      expect(result.stderr).toContain("PROJECT_ALREADY_EXISTS");
    });
    await step("The project still has only dev, with no secrets", async () => {
      const list = await app
        .cli(["--json", "env", "list", existing.projectName])
        .json<any[]>();
      expect(list.map((e) => e.name)).toEqual(["dev"]);
      const keys = await app
        .cli(["--json", "secret", "list", existing.ref])
        .json<any[]>();
      expect(keys).toEqual([]);
    });
  },
);

test(
  "init links a folder to an environment that already exists",
  {
    tag: "@init",
    annotation: about(
      "Without --from and without a terminal, `init <project>/<env>` writes dopbase.json and leaves the server as it is. A name that doesn't exist fails and creates nothing.",
    ),
  },
  async () => {
    const existing = await app.make.environment({ name: "dev" });
    const apiKey = await app.make.secret(existing);
    const repo = await tempDir(app, "repo");
    await step(`dopbase init ${existing.ref}, with no .env`, async () =>
      app.cli(["init", existing.ref], { cwd: repo }).ok(),
    );
    await step("run there sees the secret already stored", async () => {
      const result = await app
        .cli(["run", "--", ...printVar("API_KEY")], { cwd: repo })
        .ok();
      expect(result.stdout).toBe(apiKey);
    });

    const typo = `${existing.projectName}/dve`;
    const empty = await tempDir(app, "typo");
    const refused = await step(`dopbase init ${typo}`, async () =>
      app.cli(["init", typo], { cwd: empty }).fails(1),
    );
    await step("It names the environment and creates nothing", async () => {
      expect(refused.stderr).toContain(typo);
      expect(existsSync(join(empty, "dopbase.json"))).toBe(false);
      const list = await app
        .cli(["--json", "env", "list", existing.projectName])
        .json<any[]>();
      expect(list.map((e) => e.name)).toEqual(["dev"]);
    });
  },
);

test(
  "init reads stdin with --format and refuses bad input",
  {
    tag: "@init",
    annotation: about(
      "`init --from - --format json` reads secrets from stdin; stdin without --format, a missing file and a bare `init` without a terminal are refused.",
    ),
  },
  async () => {
    const project = app.uniq("api");
    const value = app.value();
    const piped = await step(
      `cat secrets.json | dopbase --json init ${project}/dev --from - --format json`,
      async () =>
        app
          .cli(
            [
              "--json",
              "init",
              `${project}/dev`,
              "--from",
              "-",
              "--format",
              "json",
            ],
            {
              stdin: JSON.stringify({ API_KEY: value }),
            },
          )
          .json(),
    );
    await step("It imports the key from stdin", async () => {
      expect(piped.secretCount).toBe(1);
      expect(await injected(app, `${project}/dev`, "API_KEY")).toBe(value);
    });
    const noFormat = await step(
      `dopbase init ${app.uniq("x")}/dev --from - without --format`,
      async () =>
        app
          .cli(["init", `${app.uniq("x")}/dev`, "--from", "-"], {
            stdin: "A=b\n",
          })
          .fails(1),
    );
    await step("stdin needs --format", async () => {
      expect(noFormat.stderr).toContain("--format");
    });
    const missing = await step(
      `dopbase init ${app.uniq("x")}/dev --from missing.env`,
      async () =>
        app
          .cli([
            "init",
            `${app.uniq("x")}/dev`,
            "--from",
            "/nonexistent/missing.env",
          ])
          .fails(1),
    );
    await step("A missing file is refused", async () => {
      expect(missing.stderr).toContain("missing.env");
    });
    const bare = await step(
      "dopbase init with no arguments and no terminal",
      async () => app.cli(["init"]).fails(1),
    );
    await step("Interactive init needs a terminal", async () => {
      expect(bare.stderr).toContain("interactive init requires a terminal");
    });
  },
);

/** A folder that already has a dopbase.toml, as its real path. */
async function folderWithProjectFile(): Promise<{ dir: string; toml: string }> {
  const dir = await realpath(await tempDir(app, "linked"));
  const toml = join(dir, "dopbase.toml");
  await writeFile(toml, 'project = "elsewhere"\n');
  return { dir, toml };
}

/**
 * The "Replace <path> to link this folder? (y/N)" prompt. It holds the
 * temp folder's path, so the 80-column terminal wraps it at a spot that
 * depends on the path's length, even mid-word; the match spans the break.
 */
const REPLACE_PROMPT = /Replace [\s\S]*?\(y\/N\)/;

/** The CLI env of root's saved login, for runs in a terminal. */
async function rootEnv(): Promise<Record<string, string>> {
  return { ...app.server.cliEnv, DOPBASE_DATA_DIR: await app.cliLogin(ROOT) };
}

test(
  "init in a terminal replaces an existing project file when you say yes",
  {
    tag: "@init",
    annotation: about(
      "With a dopbase.toml already in the folder, `init` asks before replacing it; yes removes the TOML file and writes dopbase.json.",
    ),
  },
  async () => {
    const project = app.uniq("shop");
    const { dir, toml } = await folderWithProjectFile();
    const file = await writeTemp(app, ".env", `API_KEY=${app.value()}\n`);
    const result = await step(
      `dopbase init ${project}/dev --from .env, answering y to "Replace"`,
      async () =>
        pty(["init", `${project}/dev`, "--from", file], {
          env: await rootEnv(),
          cwd: dir,
          steps: [{ wait: REPLACE_PROMPT, send: "y\r" }],
        }),
    );
    await step(
      "The TOML file is gone and dopbase.json links the folder",
      async () => {
        expect(result.code).toBe(0);
        expect(existsSync(toml)).toBe(false);
        const linked = JSON.parse(
          await readFile(join(dir, "dopbase.json"), "utf8"),
        );
        expect(linked).toMatchObject({ project, environment: "dev" });
      },
    );
  },
);

test(
  "init without a terminal leaves an existing project file alone",
  {
    tag: "@init",
    annotation: about(
      "With nobody to ask, `init` keeps the project file that's there and prints the JSON to put in dopbase.json instead.",
    ),
  },
  async () => {
    const project = app.uniq("shop");
    const { dir, toml } = await folderWithProjectFile();
    const file = await writeTemp(app, ".env", `API_KEY=${app.value()}\n`);
    const result = await step(
      `dopbase init ${project}/dev --from .env, no terminal`,
      async () =>
        app.cli(["init", `${project}/dev`, "--from", file], { cwd: dir }).ok(),
    );
    await step(
      "dopbase.toml is unchanged and the warning shows the JSON",
      async () => {
        expect(await readFile(toml, "utf8")).toBe('project = "elsewhere"\n');
        expect(existsSync(join(dir, "dopbase.json"))).toBe(false);
        expect(result.stderr).toContain(`Left ${toml} as it is.`);
        expect(result.stderr).toContain(`"project": "${project}"`);
      },
    );
  },
);

test(
  "interactive init leaves the environment out of the run hint only when the folder is linked",
  {
    tag: "@init",
    annotation: about(
      "The closing hint is `dopbase run -- <your-command>` after init linked the folder, and names project/environment when it didn't.",
    ),
  },
  async () => {
    test.setTimeout(60_000);
    const answers = (project: string) => [
      { wait: "Project/environment", send: `${project}/local\r` },
      { wait: /Create [\s\S]*?\(y\/N\)/, send: "y\r" },
      { wait: "Import into Dopbase?", send: "y\r" },
      { wait: "Delete .env now?", send: "n\r" },
    ];
    const plain = await realpath(await tempDir(app, "plain"));
    await writeFile(join(plain, ".env"), `API_KEY=${app.value()}\n`);
    const linkedProject = app.uniq("shop");
    const linked = await step(
      "dopbase init in an empty folder with a .env",
      async () =>
        pty(["init"], {
          env: await rootEnv(),
          cwd: plain,
          steps: answers(linkedProject),
        }),
    );
    await step("The hint is dopbase run -- <your-command>", async () => {
      expect(linked.code).toBe(0);
      expect(linked.output).toContain("dopbase run -- <your-command>");
    });

    const { dir } = await folderWithProjectFile();
    await writeFile(join(dir, ".env"), `API_KEY=${app.value()}\n`);
    const unlinkedProject = app.uniq("shop");
    const unlinked = await step(
      'dopbase init in a folder with a dopbase.toml, answering n to "Replace"',
      async () =>
        pty(["init"], {
          env: await rootEnv(),
          cwd: dir,
          steps: [
            ...answers(unlinkedProject).slice(0, 3),
            { wait: REPLACE_PROMPT, send: "n\r" },
            { wait: "Delete .env now?", send: "n\r" },
          ],
        }),
    );
    await step("The hint names the project and environment", async () => {
      expect(unlinked.code).toBe(0);
      expect(unlinked.output).toContain(
        `dopbase run ${unlinkedProject}/local -- <your-command>`,
      );
    });
  },
);
