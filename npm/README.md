# dopbase

[Dopbase](https://dopbase.com) is an open-source, self-hosted secrets manager for teams that are
done passing `.env` files around. This package installs the `dopbase` CLI.

```bash
npm install --global dopbase
```

Then connect to your server, sign in and run your app with its secrets:

```bash
dopbase connect https://dopbase.example.com
dopbase login
dopbase run my-app/development -- npm start
```

`dopbase run` hands the secrets to your app as environment variables and
writes no `.env` file.

## How the install works

npm downloads only the build for your machine: macOS or Linux on x64 or Arm,
or Windows on x64 (Windows on Arm runs the x64 build). Each build ships as its
own `@dopbase/<os>-<arch>` package, and the `dopbase` command starts it.
Nothing runs at install time, so it works with `--ignore-scripts`, pnpm and
Bun. If your install skips optional dependencies, the command can't find its
build and tells you so.

Install it globally rather than as a project dependency. The same binary is
also the server, which has no place in `node_modules`.

To upgrade:

```bash
npm install --global dopbase@latest
```

## More

- Web: https://dopbase.com
- Docs: https://docs.dopbase.com
- Source and releases: https://github.com/dophq/dopbase
- Other ways to install, such as the shell installer and the Docker image:
  https://docs.dopbase.com/guide/quick-start

Licensed under Apache-2.0.
