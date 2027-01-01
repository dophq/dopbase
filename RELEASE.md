# Releasing Dopbase

This runbook is the source of truth for preparing and publishing a Dopbase
release on GitHub. It is written for maintainers and AI agents.

## Release rules

- Use a stable semantic version in `MAJOR.MINOR.PATCH` form, such as `x.x.x`.
- Release branches are named `release/<version>`.
- Tags contain the version only, such as `0.1.9`; do not prefix them with `v`.
- Create the release branch from the latest `origin/main`.
- Keep unrelated changes out of the release pull request.
- A repository owner must manually review and approve the pull request.
- Publish only commits that have been merged into `main`.
- Treat pushing the tag as the publishing action: it starts
  `.github/workflows/release.yml`, which builds the artifacts and publishes the
  GitHub release.

## Information required before starting

The release request must identify the target version. If it does not, stop and
ask the owner for it; do not choose a major, minor, or patch increment without
approval.

Before changing files, fetch `main` and all tags, confirm that the target tag
does not exist, and check that the working tree is clean. Preserve any existing
work instead of overwriting or discarding it.

```bash
git fetch origin main --tags
git status --short
git tag --list <version>
```

The release may proceed when the requested version matches
`MAJOR.MINOR.PATCH`, the tag is absent, and existing work is safely accounted
for.

## 1. Create the release branch

Create the branch directly from the fetched `origin/main`:

```bash
git switch --create release/<version> origin/main
```

If `release/<version>` already exists, inspect it and ask the owner whether to
continue it. Do not recreate, reset, or overwrite the branch.

This step is complete when `git branch --show-current` prints
`release/<version>` and its starting commit is the current `origin/main`.

## 2. Update the product version and documentation

Update the version in these authoritative files:

- `package.json`
- `app/Cargo.toml`
- `snap/snapcraft.yaml`

Refresh `app/Cargo.lock` after changing `app/Cargo.toml`:

```bash
cargo check --manifest-path app/Cargo.toml
```

Search the repository for the previous product version and inspect every match.
Update user-facing documentation that describes the current release, including
`README.md` and relevant files under `docs/`. Leave historical examples,
changelog entries, dependency versions, test fixtures, protocol versions, and
format versions unchanged unless they actually refer to the product release.

```bash
rg -n '<previous-version>' README.md docs package.json app/Cargo.toml app/Cargo.lock snap
```

This step is complete when `package.json`, the `app` package in
`app/Cargo.toml`, the `app` package entry in `app/Cargo.lock` and
`snap/snapcraft.yaml` all contain the target version, and every documentation match has been reviewed.

## 3. Prepare the changelog

Find the latest semantic-version tag earlier than the target version. Then
review both the commit list and the complete diff from that tag through the
current release branch:

```bash
previous_version="$(bun scripts/github-templates.ts previous-version --version <version> --commit HEAD)"
git log --first-parent --oneline "${previous_version}..HEAD"
git diff --stat "${previous_version}..HEAD"
git diff "${previous_version}..HEAD"
```

Use the diff as the source of truth. Account for every user-visible change,
including compatibility, migration, and security effects; do not copy commit
subjects blindly.

Add a new section at the top of `CHANGELOG.md` in this form:

```markdown
## <version> - YYYY-MM-DD

One short summary paragraph, no more than 600 characters.

### Added

- A changes heres.
```

Use the current release date. Include only applicable headings from this list:
`Added`, `Improvement`, `Fixed`, `Security`, and `Note`. Every included heading
must have content. The automated release notes are generated from this section,
so do not use other heading names.

This step is complete when every user-visible change in the comparison is
represented once, the summary and headings satisfy the release-note format,
and historical changelog sections remain unchanged.

If the changelog has an unreleased section, check it against the release diff.
Keep accurate entries and correct any that do not match the code.

## 4. Verify the release preparation

Run the checks that the `CI` workflow runs on the release pull request, plus a
clean build:

```bash
bun run format:app:check
bun run lint:app
bun run clean
bun install --frozen-lockfile
bun run test:github
bun run test:docs
bun run test
bun run build
```

Also confirm the three release versions agree and the new changelog section
exists:

```bash
test "$(jq -r '.version' package.json)" = "<version>"
test "$(cargo metadata --manifest-path app/Cargo.toml --locked --no-deps --format-version 1 | jq -r '.packages[] | select(.name == "app") | .version')" = "<version>"
grep --fixed-strings "## <version> -" CHANGELOG.md
```

Resolve release-related failures before continuing. If an unrelated existing
failure remains, record the exact command and failure in the pull request and
ask the owner whether the release may proceed.

## 5. Commit and open the pull request

Review the final diff, then create one release-preparation commit:

```bash
git diff --check
git diff --stat
git diff
git status --short
git add -- <each-changed-release-file>
git commit -m "chore(release): prepare <version>"
git push --set-upstream origin release/<version>
```

Stage only files actually changed for the release. Open a pull request from
`release/<version>` to `main` using `.github/pull_request_template.md`. Include
the version, changelog summary, compatibility impact, and every verification
command and result. The pull request is ready when its template check and all
required CI checks pass.

## 6. Owner review and merge

A repository owner manually reviews the release pull request, requests any
needed corrections, and approves it. Apply corrections on the release branch
and repeat the affected checks.

The owner merges the approved pull request into `main`. Do not tag an unmerged
release branch or bypass required review and CI.

This step is complete when the pull request is merged and the release commit is
reachable from `origin/main`.

## 7. Tag the merged release

Update local `main`, identify the exact merged commit, and create an annotated
tag from that commit:

```bash
git switch main
git pull --ff-only origin main
git tag -a <version> -m "<version>"
git show --no-patch <version>
```

Before pushing, confirm the tag points to the intended commit and that its
versions and changelog entry match `<version>`. Pushing the tag is irreversible
release publication and requires explicit owner approval:

```bash
git push origin <version>
```

## 8. Verify the GitHub release

Watch the `Release` GitHub Actions workflow triggered by the tag. It must:

- verify the tag, package versions, and changelog;
- confirm the tag is a commit on `main`;
- build the Admin UI and upload its source maps to Sentry;
- build macOS and Linux archives for AMD64 and ARM64, and a Windows AMD64 zip,
  with Dopbase's Sentry projects compiled in;
- pass the e2e suites on the linux amd64 release binary;
- generate `checksums.txt`;
- generate notes from `CHANGELOG.md` and `.github/RELEASE_TEMPLATE.md`;
- publish the GitHub release and all six assets;
- publish `dopbase@<version>` and the five `@dopbase/<os>-<arch>` packages to
  npm; and
- push `dopbase/dopbase:<version>` and `latest` to Docker Hub for
  linux/amd64 and linux/arm64.

The release is complete only when the workflow succeeds, the GitHub release
named `Dopbase <version>` is visible with its notes, four tar.gz archives, the
Windows zip, and `checksums.txt`, npm shows `<version>` as the latest
`dopbase`, and Docker Hub lists the new tag. Report the release URL and
workflow result to the owner.

The source map upload signs in with the `SENTRY_AUTH_TOKEN` repository secret,
an organization auth token from the `dopbase` Sentry organization. The maps go
to the `frontend` project and never ship in the archives or the image. Without
the secret the release still builds, but Sentry shows the UI's stack traces
minified.

The server and UI DSNs are set in `release.yml` and compiled in only when the
workflow runs on `dophq/dopbase`. Builds anywhere else, forks included, have no
Sentry projects and never report.

If the workflow fails, diagnose the failure and prepare a normal reviewed fix.
Never move, delete, or replace a published tag unless the owner explicitly
authorizes recovery after reviewing the impact.

## 9. The Docker image

The `Publish Docker image` job in the `Release` workflow runs
`bun run publish:docker` once the GitHub release is out. It signs in to Docker
Hub with the `DOCKERHUB_USERNAME` and `DOCKERHUB_TOKEN` repository secrets; the
token needs Read, Write, Delete access to `dopbase/dopbase`. Read and write is
enough to push the image, but not to update the description afterwards.

The script builds `docker/Dockerfile`, which installs the GitHub release. It
stops when the release has no `checksums.txt` yet, when Docker Hub already has
the tag, or when Docker Hub has a newer version tag, so a release older than
the newest image fails this job and leaves `latest` alone. It pushes
`<version>` and `latest` for linux/amd64 and linux/arm64.

If the job fails after the GitHub release is out, run the same script from the
merged `main` after `docker login`:

```bash
bun run publish:docker -- --dry-run
bun run publish:docker
```

If the release binaries can't be downloaded, `--from-source` compiles the
checkout instead (the `source` stage of the same Dockerfile). It skips the GitHub
check and keeps the Docker Hub checks. Use it only with the owner's go-ahead,
since the image then doesn't match the release archives. That image also sends
no errors to Sentry, because only the release workflow compiles the Sentry
addresses in. `docker/DOCKERHUB.md` says the image reports errors, so correct
that for the tag you push.

After the push, the job copies `docker/DOCKERHUB.md` to the Docker Hub page.
That step runs even when the image was already there, so re-running the job
fixes a page an earlier run couldn't update. After a `publish:docker` run by
hand, paste `docker/DOCKERHUB.md` on the repository page if it changed.

## 10. The npm packages

The `Publish npm packages` job runs `bun run publish:npm` on the verified
bundle once the GitHub release is out. It builds one package per archive,
named in `npm/platforms.json` (`@dopbase/darwin-arm64`, `@dopbase/linux-x64`
and so on), with the binary in `bin/`. Then it builds `dopbase`, which holds
the `npm/bin/dopbase.js` launcher and lists every platform package as an
optional dependency at the same version. npm installs only the one that
matches the machine.

The script stops when an archive doesn't match `checksums.txt`, or when npm's
latest `dopbase` is newer than the release, since npm would otherwise make the
older version `latest`. It skips any package npm already has at this version
and publishes the platform packages before `dopbase`. If the job fails
halfway, re-run it.

There is no npm token. Each of the six packages has a trusted publisher on
npmjs.com that names this repository and `release.yml`, and npm attaches
provenance to every publish from the workflow.

### First publish

npm can only add a trusted publisher to a package that exists, so the first
version goes out by hand from an npm account that owns the `@dopbase` scope:

```bash
gh release download <version> --repo dophq/dopbase --dir /tmp/dopbase-release
npm login
bun run publish:npm -- --version <version> --assets /tmp/dopbase-release --dry-run
bun run publish:npm -- --version <version> --assets /tmp/dopbase-release
```

Then, for each of the six packages on npmjs.com, open Settings, then Trusted
publishing, and add a GitHub Actions publisher with organization `dophq`,
repository `dopbase` and workflow filename `release.yml`. Under allowed
actions, also allow `npm publish`: new publishers allow only
`npm stage publish` by default, and the workflow runs `npm publish`. Then, in
Publishing access, choose "Require two-factor authentication and disallow
tokens".

A new trusted publisher expires unless the workflow publishes with it within
two days, so set it up shortly before the next release tag, or delete and
re-add it if it lapses. Until all six are set up, the `Publish npm packages`
job fails, though the GitHub release and the Docker image still go out.

## 11. The snap

The snap goes out by hand once the GitHub release is published, because
`snap/snapcraft.yaml` downloads the release archives. Build it on Ubuntu 24.04
with `snapcraft` installed. Each architecture needs its own folder:

```bash
for arch in amd64 arm64; do
  mkdir -p "/tmp/dopbase-snap/$arch"
  cp -R snap "/tmp/dopbase-snap/$arch/"
  (cd "/tmp/dopbase-snap/$arch" && sudo snapcraft pack --destructive-mode --platform "$arch")
done
```

Install the one that matches the machine and check its version:

```bash
sudo snap install --dangerous --classic /tmp/dopbase-snap/<arch>/dopbase_<version>_<arch>.snap
dopbase -v
```

Then upload both from the `dopbase` Snap Store account. `snapcraft` also runs
on macOS for this part:

```bash
snapcraft login
snapcraft upload --release=stable dopbase_<version>_amd64.snap
snapcraft upload --release=stable dopbase_<version>_arm64.snap
```

The store only releases a classic snap after Canonical approves classic
confinement for it, which is asked for once on the
[Snapcraft forum](https://forum.snapcraft.io/c/store-requests/classic-confinement/26).

## release instruction

When asked to **release Dopbase `<version>`**, follow this runbook in order and
report each completion criterion. Pause for owner review before merge, and
pause again for explicit approval before pushing the release tag. A request to
prepare a release authorizes preparation of the branch and pull request; it
does not by itself authorize merging or publishing.
