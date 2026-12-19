// The project file (dopbase.json / dopbase.toml) and the global dopbase.toml:
// which server, project and environment a command uses, and when a server a
// project file names may receive credentials.
import { cp, mkdir, readFile, realpath, writeFile } from "node:fs/promises";
import { existsSync } from "node:fs";
import { join } from "node:path";
import { grant, printVar, tempDir } from "../harness/helpers.ts";
import {
  ROOT,
  about,
  expect,
  step,
  test,
  useServer,
  type Environment,
  type Project,
} from "../harness/index.ts";
import { freePort } from "../harness/server.ts";
import { pty } from "../harness/terminal.ts";
import { browserLogin } from "./support.ts";

// Personal tokens belong to people, so the file needs people management.
const app = useServer({ env: { DOPBASE_RBAC: "true" } });

type Client = { env: Record<string, string>; dataDir: string };

/**
 * A client with no DOPBASE_SERVER, so a project file can pick the server.
 * Its global dopbase.toml always names one: with none, the CLI falls back
 * to http://localhost:8840, which may be a real server on the machine that
 * runs the tests.
 *
 * `signedIn` copies root's saved login. The copy shares root's session, so
 * a test that logs out signs in on its own instead.
 */
async function client(
  opts: { server?: string; settings?: string; signedIn?: boolean } = {},
): Promise<Client> {
  const home = await tempDir(app, "home");
  const dataDir = join(home, "data");
  await mkdir(dataDir, { recursive: true });
  await writeFile(
    join(dataDir, "dopbase.toml"),
    `version = 2\nserver = "${opts.server ?? app.url}"\n${opts.settings ?? ""}`,
  );
  if (opts.signedIn) {
    const root = await app.cliLogin(ROOT);
    await cp(join(root, "logins"), join(dataDir, "logins"), {
      recursive: true,
    });
    await cp(join(root, "session-key"), join(dataDir, "session-key"));
  }
  return { env: { HOME: home, DOPBASE_DATA_DIR: dataDir }, dataDir };
}

/**
 * A folder holding a dopbase.json, as its real path: the CLI prints paths
 * with symlinks resolved, and macOS reaches temp folders through one.
 */
async function repo(settings: object): Promise<string> {
  const dir = await realpath(await tempDir(app, "repo"));
  await writeFile(join(dir, "dopbase.json"), JSON.stringify(settings));
  return dir;
}

/** Points `.git/HEAD` at a branch, or at a commit for a detached HEAD. */
async function checkout(dir: string, head: string): Promise<void> {
  await mkdir(join(dir, ".git"), { recursive: true });
  const text = /^[0-9a-f]{40}$/.test(head) ? head : `ref: refs/heads/${head}`;
  await writeFile(join(dir, ".git", "HEAD"), `${text}\n`);
}

/** A project with these environments, each holding its own WHERE value. */
async function environments(names: string[]): Promise<{
  project: Project;
  env: Record<string, Environment>;
  where: Record<string, string>;
}> {
  const project = await app.make.project();
  const env: Record<string, Environment> = {};
  const where: Record<string, string> = {};
  for (const name of names) {
    env[name] = await app.make.environment({ project, name });
    where[name] = await app.make.secret(env[name], "WHERE");
  }
  return { project, env, where };
}

/** `dopbase run [args] -- <print WHERE>` in `cwd`. */
function runWhere(c: Client, cwd: string, args: string[] = [], extra = {}) {
  return app.cliRaw(["run", ...args, "--", ...printVar("WHERE")], {
    env: { ...c.env, ...extra },
    cwd,
  });
}

async function runnerToken(
  env: Environment,
): Promise<{ id: string; token: string }> {
  const created = await app
    .cli(["--json", "token", "create", env.ref, "--name", app.uniq("ci")], {
      record: false,
    })
    .json();
  return { id: created.token.id, token: created.plaintextToken };
}

/** Saves `token` for the project folder `cwd`, the way CI would. */
function saveFolderToken(c: Client, cwd: string, token: string) {
  return app.cliRaw(["login", "--token"], { env: c.env, cwd, stdin: token });
}

/** A Member's personal token with read on `project`. */
async function memberToken(
  project: Project,
  level: "metadata" | "read" = "read",
): Promise<string> {
  const member = await app.make.user({ role: "Member" });
  await grant(app, member, "read", { project: project.name });
  const created = await app
    .cli(
      [
        "--json",
        "token",
        "personal",
        "create",
        "--name",
        app.uniq("pt"),
        "--level",
        level,
      ],
      { as: member, record: false },
    )
    .json();
  return created.plaintextToken;
}

async function deadUrl(): Promise<string> {
  return `http://127.0.0.1:${await freePort()}`;
}

// ---------------------------------------------------------------- servers

test(
  "a project file picks the server for its folder and the folders below it",
  {
    tag: "@config",
    annotation: about(
      "A dopbase.json naming this server wins over the global file's server, from any subfolder, and `status` names both files and the global server it didn't use.",
    ),
  },
  async () => {
    const elsewhere = await deadUrl();
    const c = await client({ server: elsewhere });
    const dir = await repo({
      $schema: "https://docs.dopbase.com/schema/dopbase.json",
      server: app.url,
    });
    const deep = join(dir, "src", "deep");
    await mkdir(deep, { recursive: true });
    const status = await step(
      "dopbase --json status, two folders down",
      async () =>
        app.cliRaw(["--json", "status"], { env: c.env, cwd: deep }).json(),
    );
    await step("The server comes from the project file", async () => {
      expect(status.server).toBe(app.url);
      expect(status.server_source).toBe("project");
      expect(status.project_file).toBe(join(dir, "dopbase.json"));
      expect(status.global_server).toBe(elsewhere);
    });
    const human = await step("dopbase status, two folders down", async () =>
      app.cliRaw(["status"], { env: c.env, cwd: deep }).stdout(),
    );
    await step(
      "It names the project file and the unused global server",
      async () => {
        // Compared as text: a Windows path's backslashes would read as
        // regex escapes such as \d and \w.
        const projectConfig = human
          .split("\n")
          .find((line) => line.startsWith("Project config:"));
        expect(
          projectConfig?.replace(/^Project config:\s+/, "").trimEnd(),
        ).toBe(join(dir, "dopbase.json"));
        expect(human).toMatch(
          new RegExp(
            `Global server:\\s+${elsewhere} \\(not used here\\)$`,
            "m",
          ),
        );
      },
    );
  },
);

test(
  "DOPBASE_SERVER wins over a project file",
  {
    tag: "@config",
    annotation: about(
      "Where a project file names a server, DOPBASE_SERVER still picks the server.",
    ),
  },
  async () => {
    const c = await client();
    const dir = await repo({ server: await deadUrl() });
    const status = await step(
      "DOPBASE_SERVER=<this server> dopbase --json status",
      async () =>
        app
          .cliRaw(["--json", "status"], {
            env: { ...c.env, DOPBASE_SERVER: app.url },
            cwd: dir,
          })
          .json(),
    );
    await step("The server comes from DOPBASE_SERVER", async () => {
      expect(status.server).toBe(app.url);
      expect(status.server_source).toBe("environment");
    });
  },
);

test(
  "--server wins over a project file",
  {
    tag: "@config",
    annotation: about(
      "Where a project file names a server, --server still picks the server.",
    ),
  },
  async () => {
    const c = await client();
    const dir = await repo({ server: await deadUrl() });
    const status = await step(
      "dopbase --json --server <this server> status",
      async () =>
        app
          .cliRaw(["--json", "--server", app.url, "status"], {
            env: c.env,
            cwd: dir,
          })
          .json(),
    );
    await step("The server comes from --server", async () => {
      expect(status.server).toBe(app.url);
      expect(status.server_source).toBe("argument");
    });
  },
);

test(
  "the nearest project file wins",
  {
    tag: "@config",
    annotation: about(
      "With a project file in a folder and another in a subfolder, commands in the subfolder use the inner one and commands above it the outer one.",
    ),
  },
  async () => {
    const outerServer = await deadUrl();
    const c = await client();
    const outer = await repo({ server: outerServer });
    const inner = join(outer, "services", "api");
    await mkdir(inner, { recursive: true });
    await writeFile(
      join(inner, "dopbase.json"),
      JSON.stringify({ server: app.url }),
    );
    const below = await step(
      "dopbase --json status in the subfolder",
      async () =>
        app.cliRaw(["--json", "status"], { env: c.env, cwd: inner }).json(),
    );
    await step("The subfolder's file applies there", async () => {
      expect(below.project_file).toBe(join(inner, "dopbase.json"));
      expect(below.server).toBe(app.url);
    });
    const above = await step(
      "dopbase --json status in the outer folder",
      async () =>
        app.cliRaw(["--json", "status"], { env: c.env, cwd: outer }).json(),
    );
    await step("The outer file applies there", async () => {
      expect(above.project_file).toBe(join(outer, "dopbase.json"));
      expect(above.server).toBe(outerServer);
    });
  },
);

test(
  "dopbase.toml wins over a dopbase.json beside it, with a warning",
  {
    tag: "@config",
    annotation: about(
      "When one folder has both project files, the TOML one applies and every command warns that the JSON one is ignored.",
    ),
  },
  async () => {
    const c = await client();
    const dir = await repo({ server: await deadUrl() });
    await writeFile(join(dir, "dopbase.toml"), `server = "${app.url}"\n`);
    const result = await step("dopbase --json status", async () =>
      app.cliRaw(["--json", "status"], { env: c.env, cwd: dir }).ok(),
    );
    await step(
      "The TOML file applies and the JSON one is named as ignored",
      async () => {
        const status = JSON.parse(result.stdout);
        expect(status.project_file).toBe(join(dir, "dopbase.toml"));
        expect(status.server).toBe(app.url);
        expect(result.stderr).toContain(
          `Dopbase warning: ignoring ${join(dir, "dopbase.json")} because ${join(dir, "dopbase.toml")} is in the same folder.`,
        );
      },
    );
  },
);

test(
  "a project file with an unknown key stops the command",
  {
    tag: "@config",
    annotation: about(
      "A typo such as `enviroment` fails with its name instead of being ignored.",
    ),
  },
  async () => {
    const c = await client();
    const dir = await repo({ server: app.url, enviroment: "dev" });
    const result = await step(
      'dopbase status with "enviroment" in dopbase.json',
      async () => app.cliRaw(["status"], { env: c.env, cwd: dir }).fails(1),
    );
    await step("It names the unknown field", async () => {
      expect(result.stderr).toContain("unknown field `enviroment`");
    });
  },
);

test(
  "a project file with an invalid server stops the command",
  {
    tag: "@config",
    annotation: about(
      "A server in a project file that isn't a valid address fails and names the file, instead of being used.",
    ),
  },
  async () => {
    const c = await client();
    const dir = await repo({ server: "nope" });
    const result = await step(
      'dopbase status with "server": "nope"',
      async () => app.cliRaw(["status"], { env: c.env, cwd: dir }).fails(1),
    );
    await step("It names the file with the invalid server", async () => {
      expect(result.stderr).toContain(
        `invalid server in ${join(dir, "dopbase.json")}`,
      );
    });
  },
);

test(
  "the global dopbase.toml refuses unknown keys",
  {
    tag: "@config",
    annotation: about(
      "`server_url` pasted from the old config.toml fails with its name instead of being ignored.",
    ),
  },
  async () => {
    const c = await client({
      settings: 'server_url = "http://x.dopbase.com"\n',
    });
    const result = await step(
      "dopbase status with server_url in dopbase.toml",
      async () => app.cliRaw(["status"], { env: c.env }).fails(1),
    );
    await step("It names server_url", async () => {
      expect(result.stderr).toContain("unknown field `server_url`");
    });
  },
);

test(
  "the global dopbase.toml refuses another version",
  {
    tag: "@config",
    annotation: about(
      "A dopbase.toml with a version other than 2 is refused instead of read as if it were version 2.",
    ),
  },
  async () => {
    const c = await client();
    const path = join(c.dataDir, "dopbase.toml");
    await writeFile(path, `version = 1\nserver = "${app.url}"\n`);
    const result = await step("dopbase status with version = 1", async () =>
      app.cliRaw(["status"], { env: c.env }).fails(1),
    );
    await step("It refuses the version", async () => {
      expect(result.stderr).toContain(
        `unsupported client configuration version 1 in ${path}`,
      );
    });
  },
);

test(
  "an old config.toml is ignored",
  {
    tag: "@config",
    annotation: about(
      "The pre-0.2 config.toml isn't read: its server_url doesn't change the server, and nothing is moved into dopbase.toml.",
    ),
  },
  async () => {
    const saved = await deadUrl();
    const c = await client({ server: saved });
    await writeFile(
      join(c.dataDir, "config.toml"),
      `server_url = "${app.url}"\n`,
    );
    const status = await step("dopbase --json status", async () =>
      app.cliRaw(["--json", "status"], { env: c.env }).json(),
    );
    await step("The server is still the one in dopbase.toml", async () => {
      expect(status.server).toBe(saved);
      expect(status.server_source).toBe("config");
    });
  },
);

// ----------------------------------------------------------- environments

test(
  "a git branch picks its environment from the project file",
  {
    tag: "@config",
    annotation: about(
      "`branches` maps a branch to an environment by its full name first, then by its last segment, and `run` names the branch it used.",
    ),
  },
  async () => {
    const { project, where } = await environments([
      "production",
      "staging",
      "development",
    ]);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
      branches: {
        main: "production",
        staging: "staging",
        "hotfix/staging": "development",
      },
    });
    for (const [branch, name, why] of [
      ["main", "production", "full name"],
      ["release/staging", "staging", "last segment"],
      ["hotfix/staging", "development", "full name before last segment"],
    ]) {
      await checkout(dir, branch);
      const result = await step(`dopbase run on ${branch}`, async () =>
        runWhere(c, dir).ok(),
      );
      await step(`${branch} uses ${name} (${why})`, async () => {
        expect(result.stdout).toBe(where[name]);
        expect(result.stderr).toContain(`from branch ${branch}`);
      });
    }
  },
);

test(
  "an unmapped branch, a detached HEAD and no git use the project file's environment",
  {
    tag: "@config",
    annotation: about(
      "When no `branches` entry matches, including a detached HEAD or a folder with no .git, `run` uses the project file's `environment` and names the file.",
    ),
  },
  async () => {
    const { project, where } = await environments([
      "production",
      "development",
    ]);
    const c = await client({ signedIn: true });
    const settings = {
      server: app.url,
      project: project.name,
      environment: "development",
      branches: { main: "production" },
    };
    const file = (dir: string) => `from ${join(dir, "dopbase.json")}`;
    const unmapped = await repo(settings);
    await checkout(unmapped, "feature-x");
    const detached = await repo(settings);
    await checkout(detached, "0123456789abcdef0123456789abcdef01234567");
    const noGit = await repo(settings);
    for (const [label, dir] of [
      ["branch feature-x", unmapped],
      ["a detached HEAD", detached],
      ["no .git", noGit],
    ]) {
      const result = await step(`dopbase run with ${label}`, async () =>
        runWhere(c, dir).ok(),
      );
      await step(`${label} uses development from the file`, async () => {
        expect(result.stdout).toBe(where.development);
        expect(result.stderr).toContain(file(dir));
      });
    }
  },
);

test(
  "a git worktree's branch is read through its .git file",
  {
    tag: "@config",
    annotation: about(
      "In a worktree, .git is a file pointing at the main repository's worktrees folder, and the branch checked out there picks the environment.",
    ),
  },
  async () => {
    const { project, where } = await environments(["production", "staging"]);
    const c = await client({ signedIn: true });
    const settings = {
      server: app.url,
      project: project.name,
      branches: { main: "production", staging: "staging" },
    };
    const main = await repo(settings);
    await checkout(main, "main");
    const gitdir = join(main, ".git", "worktrees", "wt");
    await mkdir(gitdir, { recursive: true });
    await writeFile(join(gitdir, "HEAD"), "ref: refs/heads/staging\n");
    const worktree = await repo(settings);
    await writeFile(join(worktree, ".git"), `gitdir: ${gitdir}\n`);
    const result = await step("dopbase run in the worktree", async () =>
      runWhere(c, worktree).ok(),
    );
    await step("The worktree's branch staging picks staging", async () => {
      expect(result.stdout).toBe(where.staging);
      expect(result.stderr).toContain("from branch staging");
    });
  },
);

test(
  "DOPBASE_ENV wins over the project file, in the file's project",
  {
    tag: "@config",
    annotation: about(
      "DOPBASE_ENV wins over the branch entry and the file's `environment`, and a bare name in it belongs to the project file's project.",
    ),
  },
  async () => {
    const { project, where } = await environments([
      "production",
      "staging",
      "development",
    ]);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
      branches: { main: "production" },
    });
    await checkout(dir, "main");
    const result = await step("DOPBASE_ENV=staging dopbase run", async () =>
      runWhere(c, dir, [], { DOPBASE_ENV: "staging" }).ok(),
    );
    await step("DOPBASE_ENV picks staging in the file's project", async () => {
      expect(result.stdout).toBe(where.staging);
      expect(result.stderr).toContain(`${project.name}/staging`);
      expect(result.stderr).toContain("from DOPBASE_ENV");
    });
  },
);

test(
  "an argument wins over DOPBASE_ENV in a project folder",
  {
    tag: "@config",
    annotation: about(
      "ENVIRONMENT_REF on the command line wins over DOPBASE_ENV and the project file.",
    ),
  },
  async () => {
    const { project, where } = await environments(["staging", "development"]);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "staging",
    });
    const result = await step(
      "DOPBASE_ENV=staging dopbase run development",
      async () =>
        runWhere(c, dir, ["development"], { DOPBASE_ENV: "staging" }).ok(),
    );
    await step("The argument picks development", async () => {
      expect(result.stdout).toBe(where.development);
      expect(result.stderr).toContain("from argument");
    });
  },
);

test(
  "an empty DOPBASE_ENV is refused",
  {
    tag: "@config",
    annotation: about(
      "DOPBASE_ENV set to nothing stops `run` instead of falling back to the project file.",
    ),
  },
  async () => {
    const { project } = await environments(["development"]);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    const result = await step("DOPBASE_ENV= dopbase run", async () =>
      runWhere(c, dir, [], { DOPBASE_ENV: "" }).fails(1),
    );
    await step("It says DOPBASE_ENV is empty", async () => {
      expect(result.stderr).toContain("DOPBASE_ENV is set but empty");
    });
  },
);

test(
  "a saved environment that no longer exists names where it came from",
  {
    tag: "@config",
    annotation: about(
      "When the global default, the project file's `environment` or a `branches` entry names a missing environment, `run` says which one, so you know what to change.",
    ),
  },
  async () => {
    const { project } = await environments(["development"]);
    const globalDefault = await client({
      signedIn: true,
      settings: `project = "${project.name}"\nenvironment = "gone"\n`,
    });
    const outside = await tempDir(app, "outside");
    const fromGlobal = await step(
      "dopbase run with a stale global default",
      async () => runWhere(globalDefault, outside).fails(1),
    );
    await step("It names the saved default", async () => {
      expect(fromGlobal.stderr).toContain(
        `Saved default environment ${project.name}/gone is unavailable.`,
      );
    });
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "missing",
      branches: { main: "gone" },
    });
    await checkout(dir, "feature-x");
    const fromFile = await step(
      "dopbase run with a stale project environment",
      async () => runWhere(c, dir).fails(1),
    );
    await step("It names the project file", async () => {
      expect(fromFile.stderr).toContain(
        `Environment ${project.name}/missing from ${join(dir, "dopbase.json")} is unavailable.`,
      );
    });
    await checkout(dir, "main");
    const fromBranch = await step(
      "dopbase run with a stale branch entry",
      async () => runWhere(c, dir).fails(1),
    );
    await step("It names the branch", async () => {
      expect(fromBranch.stderr).toContain(
        `Environment ${project.name}/gone from branch main is unavailable.`,
      );
    });
  },
);

test(
  "a project file without an environment falls back to the global default, in the file's project",
  {
    tag: "@config",
    annotation: about(
      "On the global file's server, a project file with only `project` uses the global default's environment name in its own project. This is intended: on another server the global default is ignored.",
    ),
  },
  async () => {
    const saved = await environments(["staging"]);
    const local = await environments(["staging"]);
    const c = await client({
      signedIn: true,
      settings: `project = "${saved.project.name}"\nenvironment = "staging"\n`,
    });
    const dir = await repo({ project: local.project.name });
    const result = await step(
      "dopbase run in a folder whose file sets only project",
      async () => runWhere(c, dir).ok(),
    );
    await step(
      "It runs staging in the project file's project, from the global file",
      async () => {
        expect(result.stdout).toBe(local.where.staging);
        expect(result.stderr).toContain(`${local.project.name}/staging`);
        expect(result.stderr).toContain(
          `from ${join(c.dataDir, "dopbase.toml")}`,
        );
      },
    );
  },
);

test(
  "the global default is ignored where a project file picks another server",
  {
    tag: "@config",
    annotation: about(
      "The global default belongs to the global file's server, so a project file naming another server never gets it filled in.",
    ),
  },
  async () => {
    const { project } = await environments(["staging"]);
    const c = await client({
      server: await deadUrl(),
      signedIn: true,
      settings: `project = "${project.name}"\nenvironment = "staging"\n`,
    });
    const dir = await repo({ server: app.url, project: project.name });
    const result = await step("dopbase run in the project folder", async () =>
      runWhere(c, dir).fails(1),
    );
    await step(
      "It asks for an environment instead of using the default",
      async () => {
        expect(result.stderr).toContain("No default environment is set.");
      },
    );
  },
);

test(
  "commands besides run take the environment from the project file",
  {
    tag: "@config",
    annotation: about(
      "`env show`, `import` and `secret rollback` leave out ENVIRONMENT_REF in a linked folder and act on the project file's environment.",
    ),
  },
  async () => {
    const { project, env, where } = await environments(["development"]);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    const shown = await step("dopbase --json env show", async () =>
      app.cliRaw(["--json", "env", "show"], { env: c.env, cwd: dir }).json(),
    );
    await step("env show shows the file's environment", async () => {
      expect(shown.id).toBe(env.development.id);
    });
    const file = join(dir, "more.env");
    await writeFile(file, "NEW_KEY=1\n");
    const imported = await step(
      "dopbase --json import more.env --dry-run",
      async () =>
        app
          .cliRaw(["--json", "import", file, "--dry-run"], {
            env: c.env,
            cwd: dir,
          })
          .json(),
    );
    await step("import plans NEW_KEY for that environment", async () => {
      expect(imported.addedKeys).toEqual(["NEW_KEY"]);
    });
    await app.make.secret(env.development, "WHERE");
    await step("dopbase secret rollback WHERE 1 --yes", async () => {
      await app
        .cliRaw(["secret", "rollback", "WHERE", "1", "--yes"], {
          env: c.env,
          cwd: dir,
        })
        .ok();
    });
    await step("WHERE has its first value again", async () => {
      expect((await runWhere(c, dir).ok()).stdout).toBe(where.development);
    });
  },
);

// ------------------------------------------------------------------ trust

test(
  "without a terminal, a server only a project file names gets no credentials",
  {
    tag: "@config",
    annotation: about(
      "A cloned repository can name any server, so `run` with a token stops until the server is trusted, and says how.",
    ),
  },
  async () => {
    const { project, env } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ server: await deadUrl() });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    const result = await step(
      "DOPBASE_TOKEN=dbs_… dopbase run, with no terminal",
      async () => runWhere(c, dir, [], { DOPBASE_TOKEN: token }).fails(1),
    );
    await step("It refuses and says how to trust the server", async () => {
      expect(result.stdout).toBe("");
      expect(result.stderr).toContain(
        `${app.url} isn't trusted yet. Run a dopbase command here in a terminal to trust it, or set DOPBASE_SERVER=${app.url}`,
      );
    });
  },
);

test(
  "status doesn't send a token to a server that isn't trusted",
  {
    tag: "@config",
    annotation: about(
      "`status` never asks about trust. For an untrusted project server it says so and doesn't ask the server who the token belongs to; once trusted, it does.",
    ),
  },
  async () => {
    const { project } = await environments(["development"]);
    const token = await memberToken(project);
    const c = await client({ server: await deadUrl() });
    const dir = await repo({ server: app.url });
    const env = { ...c.env, DOPBASE_TOKEN: token };
    const untrusted = await step(
      "DOPBASE_TOKEN=dpp_… dopbase status",
      async () => app.cliRaw(["status"], { env, cwd: dir }).stdout(),
    );
    await step(
      "It says the server isn't trusted and the role is unknown",
      async () => {
        expect(untrusted).toMatch(
          /Trusted:\s+no \(run a command here in a terminal/,
        );
        expect(untrusted).toMatch(/Role:\s+unknown/);
      },
    );
    const trusted = await step(
      "DOPBASE_SERVER=<same server> DOPBASE_TOKEN=dpp_… dopbase --json status",
      async () =>
        app
          .cliRaw(["--json", "status"], {
            env: { ...env, DOPBASE_SERVER: app.url },
            cwd: dir,
          })
          .json(),
    );
    await step(
      "With the server chosen by you, the role comes back",
      async () => {
        expect(trusted.role).toBe("Member");
      },
    );
  },
);

test(
  "answering no to the trust prompt sends nothing and saves nothing",
  {
    tag: "@config",
    annotation: about(
      "In a terminal, a no to `Trust this server … and continue?` cancels the command before the token is used, and the server stays untrusted.",
    ),
  },
  async () => {
    const { project, env, where } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ server: await deadUrl() });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    const result = await step(
      'dopbase run in a terminal, answering n to "Trust this server"',
      async () =>
        pty(["run", "--", ...printVar("WHERE")], {
          env: { ...c.env, DOPBASE_TOKEN: token },
          cwd: dir,
          steps: [{ wait: "and continue?", send: "n\r" }],
        }),
    );
    await step(
      "It's cancelled, the secret isn't read and nothing is saved",
      async () => {
        expect(result.code).toBe(130);
        expect(result.output).not.toContain(where.development);
        expect(existsSync(join(c.dataDir, "trusted-servers"))).toBe(false);
      },
    );
  },
);

test(
  "answering yes to the trust prompt trusts the server for later commands",
  {
    tag: "@config",
    annotation: about(
      "A yes adds the server to trusted-servers and the command goes on; later commands, even without a terminal, don't ask again.",
    ),
  },
  async () => {
    const { project, env, where } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ server: await deadUrl() });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    const env_ = { ...c.env, DOPBASE_TOKEN: token };
    const result = await step(
      'dopbase run in a terminal, answering y to "Trust this server"',
      async () =>
        pty(["run", "--", ...printVar("WHERE")], {
          env: env_,
          cwd: dir,
          steps: [{ wait: "and continue?", send: "y\r" }],
        }),
    );
    await step("It trusts the server and runs", async () => {
      expect(result.code).toBe(0);
      expect(result.output).toContain(`Trusted ${app.url}.`);
      expect(result.output).toContain(where.development);
      expect(await readFile(join(c.dataDir, "trusted-servers"), "utf8")).toBe(
        `${app.url}\n`,
      );
    });
    const again = await step("The same run without a terminal", async () =>
      runWhere(c, dir, [], { DOPBASE_TOKEN: token }).ok(),
    );
    await step("It runs without asking", async () => {
      expect(again.stdout).toBe(where.development);
    });
  },
);

test(
  "a server from --server or DOPBASE_SERVER is never asked about",
  {
    tag: "@config",
    annotation: about(
      "Only a server a project file picks needs trust: --server and DOPBASE_SERVER are your own choice, even inside a project folder.",
    ),
  },
  async () => {
    const { project, env, where } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ server: await deadUrl() });
    const dir = await repo({
      server: await deadUrl(),
      project: project.name,
      environment: "development",
    });
    const fromEnv = await step(
      "DOPBASE_SERVER=<this server> dopbase run, no terminal",
      async () =>
        runWhere(c, dir, [], {
          DOPBASE_TOKEN: token,
          DOPBASE_SERVER: app.url,
        }).ok(),
    );
    await step("DOPBASE_SERVER needs no trust", async () => {
      expect(fromEnv.stdout).toBe(where.development);
    });
    const fromFlag = await step(
      "dopbase --server <this server> run, no terminal",
      async () =>
        app
          .cliRaw(["--server", app.url, "run", "--", ...printVar("WHERE")], {
            env: { ...c.env, DOPBASE_TOKEN: token },
            cwd: dir,
          })
          .ok(),
    );
    await step("--server needs no trust", async () => {
      expect(fromFlag.stdout).toBe(where.development);
    });
  },
);

test(
  "a project's token counts only for the server it was saved for",
  {
    tag: "@config",
    annotation: about(
      "After the project file switches to another server, the token saved for the folder doesn't make that server trusted.",
    ),
  },
  async () => {
    const { project, env } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    await saveFolderToken(c, dir, token).ok();
    const other = await deadUrl();
    await writeFile(
      join(dir, "dopbase.json"),
      JSON.stringify({ server: other }),
    );
    const status = await step(
      "dopbase status after the file names another server",
      async () => app.cliRaw(["status"], { env: c.env, cwd: dir }).stdout(),
    );
    await step(
      "The new server isn't trusted and the token isn't used",
      async () => {
        expect(status).toMatch(/Trusted:\s+no/);
        expect(status).toMatch(/Authentication:\s+none/);
      },
    );
  },
);

// ---------------------------------------------------------- login, logout

test(
  "without a terminal, login --token in a project folder saves it for that project only",
  {
    tag: "@config",
    annotation: about(
      "With nobody to ask where to save it, `login --token` picks the narrower place: the token is used in the project folder and nowhere else.",
    ),
  },
  async () => {
    const { project, env } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    const saved = await step(
      "printf dbs_… | dopbase login --token, in the folder",
      async () => saveFolderToken(c, dir, token).stdout(),
    );
    await step("It says it saved the token for this project", async () => {
      expect(saved).toBe("Saved a runner token for this project.");
    });
    const inside = await step("dopbase --json status in the folder", async () =>
      app.cliRaw(["--json", "status"], { env: c.env, cwd: dir }).json(),
    );
    const outside = await step("dopbase --json status outside it", async () =>
      app.cliRaw(["--json", "status"], { env: c.env }).json(),
    );
    await step("Only the folder uses the token", async () => {
      expect(inside.authentication).toBe("folder_token");
      expect(outside.authentication).toBe("encrypted_session");
    });
  },
);

test(
  "in a terminal, login in a project folder asks where to save it",
  {
    tag: "@config",
    annotation: about(
      "`login` in a project folder offers this project first; picking it saves the token for the folder, and picking all projects saves it as your login for the server.",
    ),
  },
  async () => {
    // Two logins, each typed into a terminal a key at a time.
    test.setTimeout(90_000);
    const { project, env } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const settings = {
      server: app.url,
      project: project.name,
      environment: "development",
    };

    const first = await client({ signedIn: true });
    const firstDir = await repo(settings);
    const forProject = await step(
      'dopbase login --token, picking "this project only"',
      async () =>
        pty(["login", "--token"], {
          env: first.env,
          cwd: firstDir,
          steps: [
            { wait: "enter to select", send: "\r" },
            { wait: "Token:", send: `${token}\r` },
          ],
        }),
    );
    await step("It saves the token for the project", async () => {
      expect(forProject.code).toBe(0);
      expect(forProject.output).toContain(
        "Saved a runner token for this project.",
      );
      const status = await app
        .cliRaw(["--json", "status"], { env: first.env, cwd: firstDir })
        .json();
      expect(status.authentication).toBe("folder_token");
    });

    const second = await client();
    const secondDir = await repo(settings);
    await writeFile(join(second.dataDir, "trusted-servers"), `${app.url}\n`);
    const forAll = await step(
      'dopbase login --token, picking "all projects"',
      async () =>
        pty(["login", "--token"], {
          env: second.env,
          cwd: secondDir,
          steps: [
            { wait: "enter to select", send: "\x1b[B" },
            { wait: "> all projects", send: "\r" },
            { wait: "Token:", send: `${token}\r` },
          ],
        }),
    );
    await step("It saves the token as the login for the server", async () => {
      expect(forAll.code).toBe(0);
      expect(forAll.output).toContain(`Saved a runner token for ${app.url}.`);
      const status = await app
        .cliRaw(["--json", "status"], { env: second.env })
        .json();
      expect(status.authentication).toBe("encrypted_session");
    });
  },
);

test(
  "logout in a project folder removes the project's token before your login",
  {
    tag: "@config",
    annotation: about(
      "With a token saved for the folder, the first logout there removes only that token and says how to revoke it; the next one ends your login.",
    ),
  },
  async () => {
    const { project, env } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client();
    await step("dopbase login --browser, approved", async () => {
      expect((await browserLogin(app, c.env)).code).toBe(0);
    });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    await saveFolderToken(c, dir, token).ok();
    const first = await step("dopbase logout in the folder", async () =>
      app.cliRaw(["logout"], { env: c.env, cwd: dir }).ok(),
    );
    await step(
      "It removes the project's token and says how to revoke it",
      async () => {
        expect(first.stdout.trim()).toBe("Removed this project's token.");
        expect(first.stderr).toContain(
          "Revoke the runner token with dopbase token revoke or in the Admin UI when you no longer need it.",
        );
        const status = await app
          .cliRaw(["--json", "status"], { env: c.env, cwd: dir })
          .json();
        expect(status.authentication).toBe("encrypted_session");
      },
    );
    const second = await step("dopbase logout in the folder again", async () =>
      app.cliRaw(["logout"], { env: c.env, cwd: dir }).stdout(),
    );
    await step("The second logout ends your login", async () => {
      expect(second).toBe(
        `Logged out from ${app.url} and ended the session on the server.`,
      );
    });
  },
);

test(
  "logout with a saved personal token says how to revoke a personal token",
  {
    tag: "@config",
    annotation: about(
      "Logging out can't end a personal token, so it points to `token personal revoke`, not the runner token command.",
    ),
  },
  async () => {
    const { project } = await environments(["development"]);
    const token = await memberToken(project);
    const c = await client();
    await step("printf dpp_… | dopbase login --token", async () => {
      await app.cliRaw(["login", "--token"], { env: c.env, stdin: token }).ok();
    });
    const result = await step("dopbase logout", async () =>
      app.cliRaw(["logout"], { env: c.env }).ok(),
    );
    await step("It names the personal token command", async () => {
      expect(result.stderr).toContain(
        "Revoke the personal token with dopbase token personal revoke or in the Admin UI when you no longer need it.",
      );
      expect(result.stderr).not.toContain("runner token");
    });
  },
);

test(
  "a project's runner token hands a change over to your login",
  {
    tag: "@config",
    annotation: about(
      "A runner token can only read, so `secret set` in the folder uses your login instead and says so.",
    ),
  },
  async () => {
    const { project, env } = await environments(["development"]);
    const { token } = await runnerToken(env.development);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    await saveFolderToken(c, dir, token).ok();
    const value = app.value();
    const result = await step(
      "dopbase secret set NEW_KEY --stdin, in the folder",
      async () =>
        app
          .cliRaw(["secret", "set", "NEW_KEY", "--stdin"], {
            env: c.env,
            cwd: dir,
            stdin: value,
          })
          .ok(),
    );
    await step(
      "It says your login is used, and the secret is saved",
      async () => {
        expect(result.stderr).toContain(
          "Dopbase: this project's token can't do that, so your login is used instead.",
        );
        const keys = await app
          .cli(["--json", "secret", "list", env.development.ref], {
            record: false,
          })
          .json<any[]>();
        expect(keys.map((s) => s.key)).toContain("NEW_KEY");
      },
    );
  },
);

test(
  "a project's names-only token can't reveal or export through your login",
  {
    tag: "@config",
    annotation: about(
      "Revealing and exporting send a POST but only read, so a token without Read is refused there instead of handing over to your login.",
    ),
  },
  async () => {
    const { project, env, where } = await environments(["development"]);
    const token = await memberToken(project, "metadata");
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    await saveFolderToken(c, dir, token).ok();
    const reveal = await step(
      "dopbase secret get WHERE --reveal, in the folder",
      async () =>
        app
          .cliRaw(["secret", "get", env.development.ref, "WHERE", "--reveal"], {
            env: c.env,
            cwd: dir,
          })
          .fails(1),
    );
    await step("The reveal is refused, not run with your login", async () => {
      expect(reveal.stderr).not.toContain("your login is used instead");
      expect(reveal.stdout).not.toContain(where.development);
    });
    const exported = await step(
      "dopbase export --stdout, in the folder",
      async () =>
        app
          .cliRaw(["export", env.development.ref, "--stdout"], {
            env: c.env,
            cwd: dir,
          })
          .fails(1),
    );
    await step("The export is refused, not run with your login", async () => {
      expect(exported.stderr).not.toContain("your login is used instead");
      expect(exported.stdout).not.toContain(where.development);
    });
  },
);

test(
  "a revoked project token falls back to your login with a warning",
  {
    tag: "@config",
    annotation: about(
      "When the server refuses the folder's token, `run` warns and uses your login, so the command still works.",
    ),
  },
  async () => {
    const { project, env, where } = await environments(["development"]);
    const { id, token } = await runnerToken(env.development);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "development",
    });
    await saveFolderToken(c, dir, token).ok();
    await app.cli(["token", "revoke", id], { record: false }).ok();
    const result = await step("dopbase run in the folder", async () =>
      runWhere(c, dir).ok(),
    );
    await step("It warns and runs with your login", async () => {
      expect(result.stdout).toBe(where.development);
      expect(result.stderr).toContain(
        "Dopbase warning: this project's token was refused, so your login is used instead.",
      );
    });
  },
);

test(
  "a project's runner token ignores the project file's environment",
  {
    tag: "@config",
    annotation: about(
      "A committed project file often names a development environment. A runner token in that checkout still runs its own environment, so a production deploy from the repository starts.",
    ),
  },
  async () => {
    const { project, env, where } = await environments([
      "staging",
      "production",
    ]);
    const { token } = await runnerToken(env.staging);
    const c = await client({ signedIn: true });
    const dir = await repo({
      server: app.url,
      project: project.name,
      environment: "production",
    });
    await saveFolderToken(c, dir, token).ok();
    const result = await step(
      "dopbase run with a staging token, file says production",
      async () => runWhere(c, dir).ok(),
    );
    await step("It runs the token's own environment", async () => {
      expect(result.stdout).toBe(where.staging);
    });
  },
);

test(
  "a project's runner token ignores your global default",
  {
    tag: "@config",
    annotation: about(
      "The global default belongs to you, not the repository, so with no environment in the project file a runner token runs its own environment.",
    ),
  },
  async () => {
    const { project, env, where } = await environments([
      "staging",
      "production",
    ]);
    const { token } = await runnerToken(env.staging);
    const c = await client({
      signedIn: true,
      settings: `project = "${project.name}"\nenvironment = "production"\n`,
    });
    const dir = await repo({ server: app.url, project: project.name });
    await saveFolderToken(c, dir, token).ok();
    const result = await step(
      "dopbase run with a staging token, global default production",
      async () => runWhere(c, dir).ok(),
    );
    await step("It runs the token's own environment", async () => {
      expect(result.stdout).toBe(where.staging);
    });
  },
);

// ------------------------------------------------------------ env default

test(
  "env default refuses where a project file picks the server",
  {
    tag: "@config",
    annotation: about(
      "A default saved in the global file wouldn't apply where a project file picks the server, so `env default` says to set it in the project file.",
    ),
  },
  async () => {
    const { project } = await environments(["staging"]);
    const c = await client({ signedIn: true });
    const dir = await repo({ server: app.url, project: project.name });
    const result = await step(
      "dopbase env default staging, in the folder",
      async () =>
        app
          .cliRaw(["env", "default", "staging"], { env: c.env, cwd: dir })
          .fails(1),
    );
    await step("It names both files", async () => {
      expect(result.stderr).toContain(
        `${join(dir, "dopbase.json")} picks the server here, so a default saved in ${join(c.dataDir, "dopbase.toml")} wouldn't apply.`,
      );
    });
  },
);

test(
  "env default in a project folder without a server saves to the global file",
  {
    tag: "@config",
    annotation: about(
      "Where the project file doesn't pick the server, `env default <name>` works, reads the name in the file's project and saves it globally.",
    ),
  },
  async () => {
    const { project } = await environments(["staging"]);
    const c = await client({ signedIn: true });
    const dir = await repo({ project: project.name });
    const result = await step(
      "dopbase env default staging, in the folder",
      async () =>
        app
          .cliRaw(["env", "default", "staging"], { env: c.env, cwd: dir })
          .stdout(),
    );
    await step(
      "It saves the project's staging in the global file",
      async () => {
        expect(result).toBe(
          `Set ${project.name}/staging as the default environment.`,
        );
        const saved = await readFile(join(c.dataDir, "dopbase.toml"), "utf8");
        expect(saved).toContain(`project = "${project.name}"`);
        expect(saved).toContain('environment = "staging"');
      },
    );
  },
);

test(
  "env default with --server saves that server too",
  {
    tag: "@config",
    annotation: about(
      "The default belongs to a server, so saving one for --server's server also makes it the saved server, and the output says so.",
    ),
  },
  async () => {
    const { env } = await environments(["staging"]);
    const c = await client({ server: await deadUrl(), signedIn: true });
    const result = await step(
      `dopbase --server <this server> env default ${env.staging.ref}`,
      async () =>
        app
          .cliRaw(["--server", app.url, "env", "default", env.staging.ref], {
            env: c.env,
          })
          .stdout(),
    );
    await step("It saves the server with the default", async () => {
      expect(result).toContain(
        `Also saved ${app.url} as the server, because the default belongs to it.`,
      );
      const saved = await readFile(join(c.dataDir, "dopbase.toml"), "utf8");
      expect(saved).toContain(`server = "${app.url}"`);
    });
  },
);
