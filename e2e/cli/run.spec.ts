import { spawn } from "node:child_process";
import { once } from "node:events";
import { existsSync } from "node:fs";
import { readFile, readdir, writeFile } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import { printVar, tempDir } from "../harness/helpers.ts";
import {
  about,
  expect,
  step,
  test,
  useServer,
  type Environment,
} from "../harness/index.ts";
import { binaryPath, cleanEnv } from "../harness/server.ts";
import { pty } from "../harness/terminal.ts";
import { Proxy, VersionProxy, signedInEnv } from "./support.ts";

const app = useServer();

/** A runner token for `env`, made with `dopbase token create`. */
async function runnerToken(env: Environment): Promise<string> {
  const created = await app
    .cli(["--json", "token", "create", env.ref, "--name", app.uniq("ci")])
    .json();
  return created.plaintextToken;
}

/** Env for a CI machine: only the runner token and its own client dir. */
async function runnerEnv(
  token: string,
  url = app.url,
): Promise<Record<string, string>> {
  return {
    HOME: app.server.root,
    DOPBASE_SERVER: url,
    DOPBASE_TOKEN: token,
    DOPBASE_DATA_DIR: await tempDir(app, "runner"),
  };
}

test(
  "the child process sees the secrets as env vars",
  {
    tag: "@run",
    annotation: about(
      "`dopbase run <ref> -- <cmd>` starts the command with every secret as an env var, reports how many keys it loaded, and never passes DOPBASE_TOKEN on.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const apiKey = await app.make.secret(env, "API_KEY");
    const dbUrl = await app.make.secret(env, "DATABASE_URL");
    const result = await step(
      `dopbase run ${env.ref} -- sh -c 'printf "%s|%s" "$API_KEY" "$DATABASE_URL"'`,
      async () =>
        app
          .cli([
            "run",
            env.ref,
            "--",
            "sh",
            "-c",
            'printf "%s|%s" "$API_KEY" "$DATABASE_URL"',
          ])
          .ok(),
    );
    await step("The child prints both values", async () => {
      expect(result.stdout).toBe(`${apiKey}|${dbUrl}`);
    });
    await step(
      "stderr names the environment, 2 keys and source=live",
      async () => {
        expect(result.stderr).toContain(
          `Dopbase: ${env.ref} (${env.id}) on ${app.url}, from argument, 2 key(s), source=live`,
        );
      },
    );
    const byId = await step(`dopbase run ${env.id} -- … (by id)`, async () =>
      app.cli(["run", env.id, "--", ...printVar("API_KEY")]).stdout(),
    );
    await step("An environment id works as the reference", async () => {
      expect(byId).toBe(apiKey);
    });
    const missing = await step(
      `dopbase run ${env.projectName}/nope -- true`,
      async () =>
        app.cli(["run", `${env.projectName}/nope`, "--", "true"]).fails(1),
    );
    await step(
      "An unknown environment fails before starting the child",
      async () => {
        expect(missing.stderr).toContain("ENVIRONMENT_NOT_FOUND");
      },
    );
  },
);

test(
  "the child's exit code passes through",
  {
    tag: "@run",
    annotation: about(
      "`dopbase run` exits with the child's exit code, and a command that can't start fails with a message.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    await app.make.secret(env, "API_KEY");
    await step(`dopbase run ${env.ref} -- sh -c 'exit 7' exits 7`, async () => {
      await app.cli(["run", env.ref, "--", "sh", "-c", "exit 7"]).fails(7);
    });
    await step(`dopbase run ${env.ref} -- true exits 0`, async () => {
      await app.cli(["run", env.ref, "--", "true"]).ok();
    });
    const notFound = await step(
      `dopbase run ${env.ref} -- no-such-command-here`,
      async () =>
        app.cli(["run", env.ref, "--", "no-such-command-here"]).fails(),
    );
    await step("It says the command failed to start", async () => {
      expect(notFound.stderr).toContain("failed to start no-such-command-here");
    });
  },
);

test(
  "--command runs one string in a shell with the secrets",
  {
    tag: "@run",
    annotation: about(
      "`dopbase run <ref> --command '<string>'` (or `-c`) runs the string in a shell that already has the secrets, so `$NAME`, `&&` and pipes work. The shell comes from `SHELL` when it is a known shell and is `sh` otherwise, the banner names it, the string never shows, and the exit code passes through.",
    ),
  },
  async () => {
    test.skip(
      process.platform === "win32",
      "On Windows --command runs the string in cmd and ignores SHELL; these strings are POSIX sh",
    );
    const env = await app.make.environment();
    const apiKey = await app.make.secret(env, "API_KEY");
    const dbUrl = await app.make.secret(env, "DATABASE_URL");
    const script = 'printf "%s|%s" "$API_KEY" "$DATABASE_URL" && exit 7';
    const chained = await step(
      `dopbase run ${env.ref} -c '${script}'`,
      async () => app.cli(["run", env.ref, "-c", script]).fails(7),
    );
    await step(
      "The shell expanded both secrets and the exit code came back",
      async () => {
        expect(chained.stdout).toBe(`${apiKey}|${dbUrl}`);
      },
    );
    await step(
      "stderr names the shell and never the string or a value",
      async () => {
        expect(chained.stderr).toContain(
          `Dopbase: ${env.ref} (${env.id}) on ${app.url}, from argument, 2 key(s), source=live, shell=sh`,
        );
        expect(chained.stderr).not.toContain("printf");
        expect(chained.stderr).not.toContain(apiKey);
      },
    );

    const piped = await step(
      `dopbase run ${env.ref} --command 'printf %s "$API_KEY" | tr a-z A-Z'`,
      async () =>
        app
          .cli([
            "run",
            env.ref,
            "--command",
            'printf %s "$API_KEY" | tr a-z A-Z',
          ])
          .stdout(),
    );
    await step("A pipe works inside the string", async () => {
      expect(piped).toBe(apiKey.toUpperCase());
    });

    if (existsSync("/bin/bash")) {
      const bash = await step(
        `SHELL=/bin/bash dopbase run ${env.ref} -c '[[ -n $API_KEY ]] && printf bash-ok'`,
        async () =>
          app
            .cli(
              ["run", env.ref, "-c", "[[ -n $API_KEY ]] && printf bash-ok"],
              {
                env: { SHELL: "/bin/bash" },
              },
            )
            .ok(),
      );
      await step("SHELL=/bin/bash runs the string in bash", async () => {
        expect(bash.stdout).toBe("bash-ok");
        expect(bash.stderr).toContain("shell=bash");
      });
    }
    const unknown = await step(
      `SHELL=/opt/other/shell dopbase run ${env.ref} -c 'true'`,
      async () =>
        app
          .cli(["run", env.ref, "-c", "true"], {
            env: { SHELL: "/opt/other/shell" },
          })
          .ok(),
    );
    await step("A shell Dopbase doesn't know falls back to sh", async () => {
      expect(unknown.stderr).toContain("shell=sh");
    });

    const token = await runnerToken(env);
    const ci = await step(
      `DOPBASE_TOKEN=<runner token> dopbase run -c 'printf %s "$API_KEY"'`,
      async () =>
        app
          .cliRaw(["run", "-c", 'printf %s "$API_KEY"'], {
            env: await runnerEnv(token),
          })
          .ok(),
    );
    await step(
      "A runner token runs it too, and its banner leaves out the environment",
      async () => {
        expect(ci.stdout).toBe(apiKey);
        expect(ci.stderr).toContain(
          `Dopbase: 2 key(s) on ${app.url}, source=live, shell=sh`,
        );
        expect(ci.stderr).not.toContain(env.id);
      },
    );
  },
);

test(
  "--command stops on a flag mistake before it signs in",
  {
    tag: "@run",
    annotation: about(
      "`dopbase run` refuses `--command` together with a command after `--`, an empty `--command`, and a bare `{KEY}` for a mounted key, before it signs in or starts anything. With no command at all it shows the full help, which lists `--command`.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    await app.make.secret(env, "SSH_PRIVATE");
    const both = await step(
      `dopbase run ${env.ref} -c 'true' -- true`,
      async () =>
        app.cli(["run", env.ref, "-c", "true", "--", "true"]).fails(1),
    );
    const empty = await step(`dopbase run ${env.ref} -c ''`, async () =>
      app.cli(["run", env.ref, "-c", ""]).fails(1),
    );
    const bare = await step(
      `dopbase run ${env.ref} --mount SSH_PRIVATE -c 'cat {SSH_PRIVATE}'`,
      async () =>
        app
          .cli([
            "run",
            env.ref,
            "--mount",
            "SSH_PRIVATE",
            "-c",
            "cat {SSH_PRIVATE}",
          ])
          .fails(1),
    );
    await step("Each one says what to write instead", async () => {
      expect(both.stderr).toContain(
        "use --command or a command after --, not both.",
      );
      expect(empty.stderr).toContain(
        "--command needs a command, such as --command 'npm start'.",
      );
      // --command runs in cmd on Windows, which reads %NAME%.
      const variable =
        process.platform === "win32" ? '"%SSH_PRIVATE%"' : '"$SSH_PRIVATE"';
      expect(bare.stderr).toContain(
        `--command doesn't replace {SSH_PRIVATE}. Write ${variable} instead; it holds the file's path.`,
      );
      expect(bare.stderr).not.toContain("Dopbase:");
    });
    const signedOut = await step(
      `dopbase run ${env.ref} -c '' while signed out`,
      async () =>
        app.cli(["run", env.ref, "-c", ""], { as: "anonymous" }).fails(1),
    );
    await step("The check comes before sign-in", async () => {
      expect(signedOut.stderr).toContain("--command needs a command");
      expect(signedOut.stderr).not.toContain("authentication");
    });
    const help = await step("dopbase run with no command", async () =>
      app.cli(["run", env.ref]).fails(2),
    );
    await step("It shows the full help, --command included", async () => {
      const text = help.stdout + help.stderr;
      expect(text).toContain(
        "dopbase run [OPTIONS] [ENVIRONMENT_REF] --command <COMMAND>",
      );
      expect(text).toContain("-c, --command <COMMAND>");
    });
  },
);

test(
  "--command reads mounted files through their variables",
  {
    tag: "@run",
    annotation: about(
      "With `--mount KEY`, a `--command` string reads the file from `$KEY` or `${KEY}`, which hold its path. Braces in the string reach the shell untouched, and the file is gone once the command ends.",
    ),
  },
  async () => {
    test.skip(
      process.platform === "win32",
      "On Windows --command runs the string in cmd; this string is POSIX sh and checks Unix file modes",
    );
    const env = await app.make.environment();
    const pasted = `-----BEGIN OPENSSH PRIVATE KEY-----\n${app.value()}\n-----END OPENSSH PRIVATE KEY-----`;
    await app.api.must(
      "PUT",
      `/environments/${env.id}/secrets/SSH_PRIVATE`,
      { value: pasted },
      { record: false },
    );
    const dir = await tempDir(app, "mount-command");
    const expectKey = join(dir, "expect.key");
    await writeFile(expectKey, `${pasted}\n`);
    const script = [
      `cmp -s "\${SSH_PRIVATE}" '${expectKey}' || exit 41`,
      '[ "$(ls -l "$SSH_PRIVATE" | cut -c1-10)" = "-rw-------" ] || exit 42',
      'printf %s "$SSH_PRIVATE"',
    ].join(" && ");
    const result = await step(
      `dopbase run ${env.ref} --mount SSH_PRIVATE -c 'cmp -s "\${SSH_PRIVATE}" expect.key && …'`,
      async () =>
        app.cli(["run", env.ref, "--mount", "SSH_PRIVATE", "-c", script]),
    );
    await step(
      "The string read the private file through its variable",
      async () => {
        expect(result.code, result.stderr).toBe(0);
        expect(result.stderr).toContain(
          "1 key(s), 1 as a file, source=live, shell=sh",
        );
        expect(result.stdout).toContain("SSH_PRIVATE");
      },
    );
    await step("The file is gone once the command ended", async () => {
      expect(existsSync(result.stdout)).toBe(false);
      expect(existsSync(dirname(result.stdout))).toBe(false);
    });
  },
);

/** Whether process `pid` is gone, waiting up to two seconds. */
async function ended(pid: number): Promise<boolean> {
  for (let tries = 0; tries < 100; tries++) {
    try {
      process.kill(pid, 0);
    } catch {
      return true;
    }
    await new Promise((done) => setTimeout(done, 20));
  }
  return false;
}

test(
  "a stop from outside a terminal ends every step of a --command chain",
  {
    tag: "@run",
    annotation: about(
      "With no controlling terminal (CI, systemd, Kubernetes, `docker` without `-t`), `dopbase run -c 'a && b'` gives the command a process group of its own and sends a stop signal to all of it, so the step the shell was waiting on ends too and mounted files are deleted. Doppler and Infisical signal only the shell.",
    ),
  },
  async () => {
    test.skip(
      process.platform === "win32",
      "Stops the chain with SIGTERM to a process group; Windows has neither, and its --command shell is cmd",
    );
    const env = await app.make.environment();
    await app.make.secret(env, "SSH_PRIVATE");
    const cliEnv = await signedInEnv(app);
    const dir = await tempDir(app, "chain");
    const runtime = await tempDir(app, "chain-runtime");
    // `&& true` keeps the outer shell waiting on the step, the way
    // `npm run migrate && npm start` does. The step writes its own pid.
    const chain = `sh -c 'echo $$ > "$STEP_PID"; exec sleep 30' && true`;
    for (const flags of [["-c"], ["--mount", "SSH_PRIVATE", "-c"]]) {
      const label = flags.join(" ");
      const stepPid = join(dir, `${flags.length}.pid`);
      const started = await step(
        `dopbase run ${env.ref} ${label} '${chain}' with no terminal`,
        async () => {
          const child = spawn(binaryPath(), ["run", env.ref, ...flags, chain], {
            env: cleanEnv({
              ...cliEnv,
              STEP_PID: stepPid,
              XDG_RUNTIME_DIR: runtime,
            }),
            // Its own session: no controlling terminal, as under CI.
            detached: true,
            stdio: "ignore",
          });
          const exit = once(child, "exit");
          for (let tries = 0; tries < 500 && !existsSync(stepPid); tries++) {
            await new Promise((done) => setTimeout(done, 20));
          }
          const pid = Number((await readFile(stepPid, "utf8")).trim());
          return { child, exit, pid };
        },
      );
      const [code] = await step(
        `kill -TERM <dopbase pid> (${label})`,
        async () => {
          started.child.kill("SIGTERM");
          return started.exit;
        },
      );
      await step(`${label}: the chain step ended too`, async () => {
        const gone = await ended(started.pid);
        if (!gone) process.kill(started.pid, "SIGKILL");
        expect(gone).toBe(true);
        expect(code).toBe(143);
      });
      if (flags[0] === "--mount") {
        await step("The mounted file is gone", async () => {
          const root = join(runtime, `dopbase-run-${process.getuid!()}`);
          const left = (await readdir(root)).filter((name) =>
            name.startsWith("session-"),
          );
          expect(left).toEqual([]);
        });
      }
    }
  },
);

test(
  "--command gives an interactive program the terminal",
  {
    tag: "@run",
    annotation: about(
      "Programs such as `ssh` or `claude` need a real terminal. Under `dopbase run -c`, with or without `--mount`, the command sees a terminal on stdin and stdout, reads what is typed, and Ctrl+C ends it. A mounted run still deletes its files and exits 130.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const apiKey = await app.make.secret(env, "API_KEY");
    const session = [
      "[ -t 0 ] && [ -t 1 ] || exit 40",
      "printf child-ready",
      "IFS= read -r line",
      'if [ -f "$API_KEY" ]; then token=$(cat "$API_KEY"); else token=$API_KEY; fi',
      `[ "$token" = '${apiKey}' ] || exit 41`,
      'printf "got:%s" "$line"',
      "exit 23",
    ].join("\n");
    const piped = await step(
      `dopbase run ${env.ref} -c '[ -t 0 ] && echo tty || echo no-tty' with stdin piped`,
      async () =>
        app
          .cli(["run", env.ref, "-c", "[ -t 0 ] && echo tty || echo no-tty"])
          .stdout(),
    );
    await step("Piped, the command sees no terminal", async () => {
      expect(piped).toBe("no-tty");
    });
    const cliEnv = await signedInEnv(app);
    for (const flags of [["-c"], ["--mount", "API_KEY", "-c"]]) {
      const typed = await step(
        `dopbase run ${env.ref} ${flags.join(" ")} '<read a line>' in a terminal, typing ping`,
        async () =>
          pty(["run", env.ref, ...flags, session], {
            env: cliEnv,
            steps: [{ wait: "child-ready", send: "ping\r" }],
          }),
      );
      await step(
        `${flags.join(" ")}: the command saw the terminal and read the keys`,
        async () => {
          expect(typed.code, typed.output).toBe(23);
          expect(typed.output).toContain("got:ping");
          expect(typed.output).toContain("shell=sh");
        },
      );
    }
    const runtime = await tempDir(app, "runtime");
    const stopped = await step(
      `dopbase run ${env.ref} --mount API_KEY -c 'sleep 30' in a terminal, pressing Ctrl+C`,
      async () =>
        pty(
          [
            "run",
            env.ref,
            "--mount",
            "API_KEY",
            "-c",
            '[ -f "$API_KEY" ] || exit 40; printf child-ready; sleep 30',
          ],
          {
            env: { ...cliEnv, XDG_RUNTIME_DIR: runtime },
            steps: [{ wait: "child-ready", send: "\x03" }],
          },
        ),
    );
    await step("Ctrl+C ended it, and the mounted file is gone", async () => {
      expect(stopped.code, stopped.output).toBe(130);
      const root = join(runtime, `dopbase-run-${process.getuid!()}`);
      const left = (await readdir(root)).filter((name) =>
        name.startsWith("session-"),
      );
      expect(left).toEqual([]);
    });
  },
);

test(
  "run works with a runner token in DOPBASE_TOKEN",
  {
    tag: ["@run", "@tokens"],
    annotation: about(
      "With only a runner token, `dopbase run -- <cmd>` uses the token's environment, keeps it out of the output, and refuses a reference to another environment.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const value = await app.make.secret(env, "API_KEY");
    const token = await step(
      `dopbase token create ${env.ref} --name ci`,
      async () => runnerToken(env),
    );
    const ci = await runnerEnv(token);
    const result = await step(
      "DOPBASE_TOKEN=dbs_… dopbase run -- sh -c …",
      async () =>
        app.cliRaw(["run", "--", ...printVar("API_KEY")], { env: ci }).ok(),
    );
    await step(
      "The child gets the value; stderr doesn't name the environment",
      async () => {
        expect(result.stdout).toBe(value);
        expect(result.stderr).toContain(
          `Dopbase: 1 key(s) on ${app.url}, source=live`,
        );
        expect(result.stderr).not.toContain(env.ref);
      },
    );
    const tokenSeen = await step(
      "The child doesn't see DOPBASE_TOKEN",
      async () =>
        app
          .cliRaw(["run", "--", ...printVar("DOPBASE_TOKEN")], { env: ci })
          .stdout(),
    );
    await step("It prints nothing", async () => {
      expect(tokenSeen).toBe("");
    });
    await step(
      `DOPBASE_TOKEN=… dopbase run ${env.ref} -- … checks the reference`,
      async () => {
        const same = await app
          .cliRaw(["run", env.ref, "--", ...printVar("API_KEY")], { env: ci })
          .stdout();
        expect(same).toBe(value);
      },
    );
    const other = await app.make.environment();
    const refused = await step(
      `DOPBASE_TOKEN=… dopbase run ${other.ref} -- true`,
      async () =>
        app.cliRaw(["run", other.ref, "--", "true"], { env: ci }).fails(1),
    );
    await step("A reference to another environment is refused", async () => {
      expect(refused.stderr).toContain(
        `The runner token cannot access ${other.ref}`,
      );
    });
  },
);

test(
  "run falls back to the encrypted cache when the server is down",
  {
    tag: "@run",
    annotation: about(
      "After one live run, `dopbase run` with the server unreachable uses the encrypted cache and warns; with no cache it refuses to start the child.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const value = await app.make.secret(env, "API_KEY");
    const token = await runnerToken(env);
    const proxy = await Proxy.start(app.server.port);
    try {
      const ci = await runnerEnv(token, proxy.url);
      const live = await step(
        "dopbase run -- … while the server is up",
        async () =>
          app.cliRaw(["run", "--", ...printVar("API_KEY")], { env: ci }).ok(),
      );
      await step("It loads live and fills the cache", async () => {
        expect(live.stdout).toBe(value);
        expect(live.stderr).toContain("source=live");
      });
      await step("The server goes away", async () => {
        await proxy.cut();
      });
      const cached = await step(
        "dopbase run -- … with the server down",
        async () =>
          app.cliRaw(["run", "--", ...printVar("API_KEY")], { env: ci }).ok(),
      );
      await step("The child still gets the value, from the cache", async () => {
        expect(cached.stdout).toBe(value);
        expect(cached.stderr).toContain("Using encrypted cache fetched at");
        expect(cached.stderr).toContain("source=cache");
      });
      const fresh = await runnerEnv(token, proxy.url);
      const nothing = await step(
        "dopbase run -- … with the server down and no cache",
        async () =>
          app
            .cliRaw(["run", "--", "sh", "-c", "echo started"], { env: fresh })
            .fails(1),
      );
      await step("It refuses and never starts the child", async () => {
        expect(nothing.stderr).toContain(
          "no usable encrypted cache is available",
        );
        expect(nothing.stdout).not.toContain("started");
      });
    } finally {
      await proxy.cut().catch(() => {});
    }
  },
);

test(
  "run waits for a slow server and still loads live secrets",
  {
    tag: "@run",
    annotation: about(
      "With a cache at hand and a server that takes 8 seconds to answer, `dopbase run` waits and starts the child with the live value.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    await app.make.secret(env, "API_KEY");
    const token = await runnerToken(env);
    const proxy = await VersionProxy.start(app.url);
    try {
      const ci = await runnerEnv(token, proxy.url);
      const run = () =>
        app.cliRaw(["run", "--", ...printVar("API_KEY")], { env: ci }).ok();
      await step("dopbase run -- … fills the cache", run);
      const changed = await step(
        "API_KEY changes, and the server slows down to 8 seconds",
        async () => {
          proxy.delayMs = 8_000;
          return app.make.secret(env, "API_KEY");
        },
      );
      const slow = await step("dopbase run -- … on the slow server", run);
      await step("The child gets the new value, live", async () => {
        expect(slow.stdout).toBe(changed);
        expect(slow.stderr).toContain("source=live");
      });
    } finally {
      await proxy.close();
    }
  },
);

test(
  "run gives up on a hanging server after 15 seconds and uses the cache",
  {
    tag: "@run",
    annotation: about(
      "When the server takes the request and never answers, `dopbase run` stops waiting after 15 seconds, says so and starts the child with the cached value.",
    ),
  },
  async () => {
    test.setTimeout(60_000);
    const env = await app.make.environment();
    const value = await app.make.secret(env, "API_KEY");
    const token = await runnerToken(env);
    const proxy = await VersionProxy.start(app.url);
    try {
      const ci = await runnerEnv(token, proxy.url);
      const run = () =>
        app
          .cliRaw(["run", "--", ...printVar("API_KEY")], {
            env: ci,
            timeoutMs: 40_000,
          })
          .ok();
      await step("dopbase run -- … fills the cache", run);
      const hung = await step(
        "dopbase run -- … on a server that never answers",
        async () => {
          proxy.delayMs = 120_000;
          return run();
        },
      );
      await step(
        "It says why, and the child gets the cached value",
        async () => {
          expect(hung.stdout).toBe(value);
          expect(hung.stderr).toContain(
            `Dopbase at ${proxy.url} did not complete the runtime fetch within 15 seconds. Using encrypted cache fetched at`,
          );
          expect(hung.stderr).toContain("source=cache");
        },
      );
    } finally {
      await proxy.close();
    }
  },
);

test(
  "names that load code are left out unless --only names them",
  {
    tag: "@run",
    annotation: about(
      "Secrets named PAGER, GIT_SSH_COMMAND or PYTHONPATH could make the child run code, so `dopbase run` doesn't inject them; naming one with `--only` passes it through.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const apiKey = await app.make.secret(env, "API_KEY");
    const pager = await app.make.secret(env, "PAGER");
    const sshCommand = await app.make.secret(env, "GIT_SSH_COMMAND");
    const pythonPath = await app.make.secret(env, "PYTHONPATH");
    const show =
      'printf "%s|%s|%s|%s" "$API_KEY" "$PAGER" "$GIT_SSH_COMMAND" "$PYTHONPATH"';

    const all = await step(`dopbase run ${env.ref} -- …`, async () =>
      app.cli(["run", env.ref, "--", "sh", "-c", show]).stdout(),
    );
    await step("Only API_KEY comes from Dopbase", async () => {
      const [key, ...rest] = all.split("|");
      expect(key).toBe(apiKey);
      for (const value of [pager, sshCommand, pythonPath]) {
        expect(rest).not.toContain(value);
      }
    });
    const named = await step(
      `dopbase run ${env.ref} --only PAGER -- …`,
      async () =>
        app
          .cli(["run", env.ref, "--only", "PAGER", "--", ...printVar("PAGER")])
          .stdout(),
    );
    await step("Naming PAGER with --only passes it", async () => {
      expect(named).toBe(pager);
    });
  },
);

test(
  "key selection flags include or exclude the right keys",
  {
    tag: "@run",
    annotation: about(
      "`--only` injects just the named keys and stops on a missing one unless `--allow-missing`; `--preserve-env` keeps a variable the caller already set.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const apiKey = await app.make.secret(env, "API_KEY");
    const dbUrl = await app.make.secret(env, "DATABASE_URL");
    await app.make.secret(env, "PORT", "9000");
    const both = 'printf "%s|%s|%s" "$API_KEY" "$DATABASE_URL" "$PORT"';

    const only = await step(
      `dopbase run ${env.ref} --only API_KEY -- …`,
      async () =>
        app
          .cli(["run", env.ref, "--only", "API_KEY", "--", "sh", "-c", both])
          .ok(),
    );
    await step("Only API_KEY reaches the child", async () => {
      expect(only.stdout).toBe(`${apiKey}||`);
      expect(only.stderr).toContain("1 of 3 key(s)");
    });
    const list = await step(
      `dopbase run ${env.ref} --only API_KEY,DATABASE_URL -- …`,
      async () =>
        app
          .cli([
            "run",
            env.ref,
            "--only",
            "API_KEY,DATABASE_URL",
            "--",
            "sh",
            "-c",
            both,
          ])
          .stdout(),
    );
    await step("A comma list injects both", async () => {
      expect(list).toBe(`${apiKey}|${dbUrl}|`);
    });
    const missing = await step(
      `dopbase run ${env.ref} --only NOPE -- true`,
      async () =>
        app.cli(["run", env.ref, "--only", "NOPE", "--", "true"]).fails(1),
    );
    await step("A key that isn't stored stops the run", async () => {
      expect(missing.stderr).toContain("NOPE");
    });
    const allowed = await step(
      `dopbase run ${env.ref} --only API_KEY,NOPE --allow-missing -- …`,
      async () =>
        app
          .cli([
            "run",
            env.ref,
            "--only",
            "API_KEY,NOPE",
            "--allow-missing",
            "--",
            ...printVar("API_KEY"),
          ])
          .ok(),
    );
    await step("--allow-missing warns and runs", async () => {
      expect(allowed.stdout).toBe(apiKey);
      expect(allowed.stderr).toContain(
        "Dopbase warning: --only key(s) not stored: NOPE",
      );
    });
    const preserved = await step(
      `PORT=8080 dopbase run ${env.ref} --preserve-env PORT -- …`,
      async () =>
        app
          .cli(
            ["run", env.ref, "--preserve-env", "PORT", "--", "sh", "-c", both],
            {
              env: { PORT: "8080" },
            },
          )
          .ok(),
    );
    await step(
      "The caller's PORT wins; the other keys are injected",
      async () => {
        expect(preserved.stdout).toBe(`${apiKey}|${dbUrl}|8080`);
        expect(preserved.stderr).toContain(
          "Dopbase: kept existing value for: PORT",
        );
      },
    );
    const overridden = await step(
      `PORT=8080 dopbase run ${env.ref} -- … without --preserve-env`,
      async () =>
        app
          .cli(["run", env.ref, "--", ...printVar("PORT")], {
            env: { PORT: "8080" },
          })
          .stdout(),
    );
    await step("Without the flag the stored PORT replaces it", async () => {
      expect(overridden).toBe("9000");
    });
  },
);

test(
  "--mount hands the command a secret as a file and removes it afterwards",
  {
    tag: "@run",
    annotation: about(
      "`dopbase run --mount KEY` writes the secret to a private file, puts its path in the variable and where {KEY} appears, and deletes the file when the command ends. A binary file secret is decoded, a pasted key gets its final line break, other secrets stay variables, and a runner token can mount too.",
    ),
  },
  async () => {
    const env = await app.make.environment();
    const apiKey = await app.make.secret(env, "API_KEY");
    const keystore = Buffer.from([0xfe, 0xed, 0xfe, 0xed, 0x00, 0x02]);
    // A private key pasted without its final line break, which ssh refuses.
    const pasted = `-----BEGIN OPENSSH PRIVATE KEY-----\n${app.value()}\n-----END OPENSSH PRIVATE KEY-----`;
    await app.api.must(
      "PUT",
      `/environments/${env.id}/secrets/ANDROID_KEYSTORE`,
      {
        value: keystore.toString("base64"),
        file: { name: "release.jks", encoding: "base64" },
      },
      { record: false },
    );
    await app.api.must(
      "PUT",
      `/environments/${env.id}/secrets/SSH_PRIVATE`,
      { value: pasted },
      { record: false },
    );
    const dir = await tempDir(app, "mount");
    const expectKeystore = join(dir, "expect.jks");
    const expectKey = join(dir, "expect.key");
    await writeFile(expectKeystore, new Uint8Array(keystore));
    await writeFile(expectKey, `${pasted}\n`);
    // Exits 0 only when every file is exactly right, then prints where the
    // key and the keystore were mounted, one per line.
    const check = [
      '[ "$1" = "$SSH_PRIVATE" ] || exit 41',
      `cmp -s "$ANDROID_KEYSTORE" '${expectKeystore}' || exit 42`,
      `cmp -s "$SSH_PRIVATE" '${expectKey}' || exit 43`,
      // Windows has no mode bits: the file keeps the ACL of its folder.
      ...(process.platform === "win32"
        ? []
        : [
            '[ "$(ls -l "$SSH_PRIVATE" | cut -c1-10)" = "-rw-------" ] || exit 45',
          ]),
      `[ "$API_KEY" = '${apiKey}' ] || exit 46`,
      'echo "$SSH_PRIVATE"',
      'printf %s "$ANDROID_KEYSTORE"',
    ].join("\n");
    const mountArgs = [
      "--mount",
      "ANDROID_KEYSTORE,SSH_PRIVATE",
      "--",
      "sh",
      "-c",
      check,
      "sh",
      "{SSH_PRIVATE}",
    ];

    const result = await step(
      `dopbase run ${env.ref} --mount ANDROID_KEYSTORE,SSH_PRIVATE -- sh check.sh {SSH_PRIVATE}`,
      async () => app.cli(["run", env.ref, ...mountArgs]),
    );
    const [keyPath = "", keystorePath = ""] = result.stdout.split("\n");
    await step("The command saw both files, exactly right", async () => {
      expect(result.code, result.stderr).toBe(0);
      expect(result.stderr).toContain("3 key(s), 2 as files");
      // Checked here, not in sh: Windows paths use backslashes.
      expect(basename(keystorePath)).toBe("release.jks");
      expect(basename(dirname(keystorePath))).toBe("ANDROID_KEYSTORE");
    });
    await step("The files are gone once the command ended", async () => {
      expect(keyPath).toContain("SSH_PRIVATE");
      expect(existsSync(keyPath)).toBe(false);
      expect(existsSync(dirname(keyPath))).toBe(false);
    });

    const token = await runnerToken(env);
    const ci = await step(
      "DOPBASE_TOKEN=<runner token> dopbase run --mount …",
      async () =>
        app.cliRaw(["run", ...mountArgs], { env: await runnerEnv(token) }),
    );
    await step("A runner token mounts the same files", async () => {
      expect(ci.code, ci.stderr).toBe(0);
      expect(ci.stderr).toContain("2 as files");
      expect(existsSync(ci.stdout.split("\n")[0]!)).toBe(false);
    });

    const missing = await step(
      `dopbase run ${env.ref} --mount NO_SUCH_KEY -- true`,
      async () =>
        app
          .cli(["run", env.ref, "--mount", "NO_SUCH_KEY", "--", "true"])
          .fails(1),
    );
    const leftOut = await step(
      `dopbase run ${env.ref} --only API_KEY --mount SSH_PRIVATE -- true`,
      async () =>
        app
          .cli([
            "run",
            env.ref,
            "--only",
            "API_KEY",
            "--mount",
            "SSH_PRIVATE",
            "--",
            "true",
          ])
          .fails(1),
    );
    await step("A key that can't be mounted stops the run", async () => {
      expect(missing.stderr).toContain(
        "--mount key(s) not stored in this environment: NO_SUCH_KEY. The child was not started.",
      );
      expect(leftOut.stderr).toContain("left out by --only");
    });
  },
);
