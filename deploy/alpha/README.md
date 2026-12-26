# Public alpha packages

Choose a prerelease on [GitHub Releases](https://github.com/prism3d-app/prism3d/releases).
For calendar releases, download `release.json` and check `products.workshop` or
`products.filament` for **your product's version**. An `unchanged` entry links to
an earlier release. Use that release's installation guide, `SHA256SUMS` and
`digests.json`. A later repository tag does not mean you missed an update.
`unavailable` means no standalone package exists yet.

Use the product version without a leading `v` for `version` in all examples below.
The examples show a calendar version, not a promise that it has shipped.
For the original [v0.1.0-alpha.1](https://github.com/prism3d-app/prism3d/releases/tag/v0.1.0-alpha.1),
use that release's own instructions and assets. An alpha is for evaluation; back up your data
and keys before changing versions. The [public Install guides](https://prism3d.app/docs/install/)
are for the beta.

The two prereleases `v0.1.0-alpha.1` and `v2026.12.0-alpha.1` predate the
organization rename. Their files and signing identities are immutable.
Verify the original files before changing the registry owner in a working
copy of the Compose file or overriding the chart's image repositories.
Use `prism3d-app` to pull packages, but use the original owner recorded in
`digests.json` for the digest lookup and signing workflow identity.

The four images and three OCI charts are public on GHCR after initial setup.
Neither a GitHub account nor a registry login is needed to install them.
Images support Linux on `amd64` and `arm64`.

| Product | Images under `ghcr.io/prism3d-app/` | Charts under `oci://ghcr.io/prism3d-app/charts/` |
| --- | --- | --- |
| Prism3D workshop | `prism3d`, `prism3d-projects` | `prism3d` |
| Workshop with a Linux USB camera | `prism3d-usb` instead of `prism3d` | Use the Compose camera overlay for device access |
| Standalone Filament | `prism3d-filament` | `filament` |
| Optional single-instance Postgres | Upstream Postgres | `prism3d-postgres` |

## Install a specific version

Choose one product per installation. The [deployment guide](deployment.md)
describes databases, secrets,
HTTPS, backups and recovery. Use those instructions with the following
published packages **instead of** building images or using chart paths.
Do not share databases, settings keys or sessions across installations.

### Compose

Download `SHA256SUMS` and the selected product's `*-compose-*.tar.gz` from
the same prerelease into an empty directory. For standalone Filament:

```sh
version=2026.12.0-alpha.2
archive="filament-compose-$version.tar.gz"
grep -F "  $archive" SHA256SUMS | sha256sum --check -
tar -xzf "$archive"
```

For a disposable local sandbox, in a private shell:

```sh
export FILAMENT_STANDALONE_SESSION_KEY="$(openssl rand -base64 32)"
docker compose -p inventory -f compose.filament.yaml up -d --wait --no-build
docker compose -p inventory -f compose.filament.yaml logs filament | grep 'Setup code'
```

Open `http://localhost:18080/login`. For the workshop, verify and extract
`prism3d-compose-$version.tar.gz` instead. Use `PRISM3D_SESSION_KEY`, project
`workshop`, file `compose.yaml`, service `prism3d` and port `8080`. Use
separate browser profiles on localhost; cookies are shared across ports.
Keep the setup code private. On a persistent installation, preserve the
session key across restarts and supply it from a secret manager.

### Helm

Use a prepared namespace with the required Secrets and local persistent
storage. SQLite-first versions need no PostgreSQL URLs unless explicitly
configured for PostgreSQL. Both charts' `auth` Secret needs `PRISM3D_SESSION_KEY`.
The workshop needs Kubernetes 1.33 or later and its own settings encryption
key. With the workflow enabled it also needs `PRISM3D_HOST_GRANT_HISTORY`.
See the [deployment guide](deployment.md#install-with-helm) for local disk
classes, per-owner PostgreSQL opt-in and optional managed S3 destinations.

```sh
version=2026.12.0-alpha.2
helm install inventory oci://ghcr.io/prism3d-app/charts/filament \
  --version "$version" -n inventory --wait \
  --set publicUrl=https://filament.example.org,existingSecret=auth
```

Each application chart defaults to its own release's image versions. For the
optional database chart use `support.postgres.version` from `release.json`. Use a fresh
installation; older alpha schemas do not upgrade in place.

## Verify an image

`digests.json` on each prerelease records the immutable OCI digests. Verify
the signature on the image index, not an individual architecture:

```sh
version=2026.12.0-alpha.2
image=ghcr.io/prism3d-app/prism3d-filament
digest=$(jq -er --arg ref "$image:$version" '.[$ref]' digests.json)
cosign verify "$image@$digest" \
  --certificate-identity "https://github.com/prism3d-app/prism3d/.github/workflows/publish.yml@refs/tags/v$version" \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
docker buildx imagetools inspect "$image@$digest" --format '{{json .SBOM}}'
docker buildx imagetools inspect "$image@$digest" --format '{{json .Provenance}}'
```

## Compare an installation with its published release

About shows the installed build. It makes no requests to check for updates.
In published builds with **Settings → General → Release updates**, a local Admin
can turn on manual checks and choose **Check now**. This is off by default.
GitHub sees the server's address but not which product or version is installed.
The server compares releases locally, notifies you only about your product and
channel, and never installs or restarts anything. Turn off checks to clear the result.

### Checking an alpha installed before the repository move

Workshop and standalone Filament `2026.12.0-alpha.1` cannot reliably use
**Check now** after the move. They reject GitHub's redirect and expect the
old package locations even if they receive a newer release list. A failed
check can leave an earlier result on screen. Retrying does not update the
checker.

Read the installed version in **About**. On a separate machine, use a
current checkout of [Prism3D](https://github.com/prism3d-app/prism3d) with
the migration included, up-to-date Git tags and `gh` read access. From
the repository root, substitute your installed version without the `v`:

```sh
python3 -m tools.release.updates --github --channel alpha --product workshop --installed 2026.12.0-alpha.1
```

Use `--product filament` for standalone Filament. The command reads published GitHub release
metadata using your GitHub CLI session; it never connects to the workshop. The
product and installed version stay local. It does not run on a schedule. An
`update` of `null` means no newer verified version for that product. An error
means the check could not be completed, **not** that you are up to date.
This comparison does not repair Settings or install anything. To restore
in-app checks, choose a build of **your product** that includes the new
checker. Review its release notes, back up your data and keys, and follow
[the installation instructions](#install-a-specific-version) using fresh
databases. Keep the old installation and its matching backup for recovery.

## Maintainers: enable publishing only after approval

[Publish public packages](../../.github/workflows/publish.yml) is off by
default. Merging this workflow is **not** approval to publish. For a local
dry run, run `python3 -B -m unittest discover -s tools/release -t . -p '*_test.py'`
at the repository root with Helm, Compose and mikefarah `yq` v4 installed. It stages
the downloads from this checkout and exercises the publishing safeguards without
registry credentials. It never publishes.

### Review a release without publishing

From a clean, reviewed commit on `origin/main`, fetch current history and run the
read-only planner. `gh` needs read access to GitHub releases, not registry credentials.
Save the plan **outside** the checkout. The default month is UTC.

```sh
git fetch origin main --tags
python3 -m tools.release.plan --github
```

Use the selection to write `../changes.json` outside the checkout. Give each
updated application one to ten short, plain-text changes. Omit unchanged and
unavailable products and the optional database chart. For example, for a
shared inventory change:

```json
{
  "workshop": ["Spool totals now include refills."],
  "filament": ["Spool totals now include refills."]
}
```

Review the wording against the actual packages. Do not include credentials,
workshop details, markup, URLs or commit lists. The reviewed plan, including
these notes, will be public. A dry run can omit notes; publication cannot.

```sh
python3 -m tools.release.plan --github --notes ../changes.json
python3 -m tools.release.plan --github --notes ../changes.json --json > ../prism3d-plan.json
```

The first [calendar release](../../docs/adr/0032-product-releases.md) after
`v0.1.0-alpha.1` stages all current packages. After that, compare each product with
its own last published source. Review each reason, the source SHA, version, distribution
files and upgrade instructions. Do not tag a no-op. See the
[release plan and recovery rules](../../docs/development/ci.md#selective-alpha-releases)
for exceptions and retries.

The planner proposes a version; it does **not** reserve it. To review a specific
release line pass `--month 2026.12 --revision 0` to both commands, for example.
Previews for `--channel dev`, `beta`, `rc` or `stable` do not enable publication.

### Publish only after explicit approval

1. Keep immutable GitHub releases enabled. Protect `v*` tags with a ruleset limiting creation to release managers
   and prohibiting updates and deletion. Allow the repository's Actions
   token to write its packages and the organization to host public packages.
   Do not supply a personal access token.
2. After authorization, set the Actions repository variable `GHCR_PUBLISH`
   to `true`. **Merging to `main` or completing CI never publishes anything.**
   The authorized release owner must use the exact `tag` and `sha` from the approved
   JSON and the complete JSON as the **annotated tag message** (Git's `-F` option).
   The message is public: never include secrets or installation data. Only a new,
   protected `vYYYY.M.R-alpha.N` tag with a matching plan builds the selected
   images and charts, advances their image-only `alpha` aliases and creates a
   GitHub prerelease. The images record the tagged commit SHA.
   No path publishes `edge` or `latest`. Wait for one alpha to finish before
   tagging another.
3. **First publication:** [GHCR defaults new packages to private](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry).
   In the [organization's packages](https://github.com/orgs/prism3d-app/packages),
   open each new package's **Package settings → Change visibility → Public**.
   A package admin must do this once per package, including all three charts.
   Visibility applies to the entire package, **not** to individual tags.
4. If `public` stops on a private package, fix visibility and choose **Re-run
   failed jobs** on the same run. A clean runner checks both platforms, the
   image signatures, and each chart against the release download before any
   channel moves or release is announced. For a partial upload, use the same
   retry: existing indexes and charts must match the original run's artifacts.
   Never move a Git tag or replace an existing version. If artifacts expired
   or differ, investigate and choose a new version. If GitHub failed during
   asset upload, inspect any draft before retrying. Registry writes and the
   GitHub release are not one atomic operation.
