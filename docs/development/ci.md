# CI and tooling

This guide covers how workflows and build tooling are written, which language each kind of code uses, and how to run the checks. How a test is written and judged is in [testing](testing.md).

Report the command, the result, and what it did not cover. A missing toolchain is a blocked check, not a pass.

## Tooling languages

Each kind of code has one language and one place. Do not introduce another.

| Code | Where | Language | Tests |
| --- | --- | --- | --- |
| Services and libraries | `crates/`, `host/service/`, `apps/*/service/` | Rust ([guide](rust.md)) | `cargo test` |
| Web apps, static site, release entry points and Playwright scenarios | `apps/*/web/`, `site/`, `host/web/`, `shared/web/`, `e2e/` | TypeScript ([guide](typescript.md)) | `bun test`, Playwright |
| Build, CI and release tooling that runs on a runner or a developer's machine | `tools/` | Python | `unittest` files named `*_test.py` in a `tests/` folder beside the code |
| What runs or is read inside a container | `deploy/container/` | POSIX `sh` | A Python test under `tools/` that runs the script with stand-in commands |
| Wrappers of a few lines that start Compose or Playwright | `e2e/run*.sh`, `.agents/` | POSIX `sh` | None while they decide nothing |

- TypeScript is for the web apps and their browser tests. Do not write tooling in it.
- Python is for tooling only. It never tests or probes product behavior ([which suite proves it](testing.md#which-suite-proves-it)), and neither the Rust services nor the shipped web code depend on it.
- Shell is for a container that has no Python, or for a wrapper with nothing to decide. A script that parses data, keeps state across steps or has a branch worth testing is Python under `tools/`.
- The optional root [justfile](../../justfile) names local commands. Keep owner selection, validation and sandbox management in the existing tools, not in recipes. CI does not require `just`.
- Do not add a `scripts/` folder or a loose script at the root. New tooling goes in the area of `tools/` it belongs to.

Two files predate this layout and stay where they are until the catalog build replaces them: `scripts/filaments.ts`, which a Bun build stage runs, and `docker/fetch-catalog.sh`.

### What is in `tools/`

| Area | Holds |
| --- | --- |
| `tools/ci/` | PR checks: affected-owner selection, the RWX planner and commands, migration numbers, attribution, owner test runners, the [ratchet](#ratchet), and coverage under `tools/ci/coverage/` |
| `tools/design/` | Generating the token stylesheet and `tokens.md` from the committed [Figma export](../design/figma-export.md), and checking that they are current |
| `tools/e2e/` | Running a browser suite against its own disposable Compose sandbox |
| `tools/packaging/` | Checks of the Compose and Helm packages under `deploy/` |
| `tools/release/` | Staging the alpha downloads and publishing to GHCR |
| `tools/profiling/` | Turning a `perf` recording into the profile Repowise receives |
| `tools/process.py`, `tools/repowise.py`, `tools/workflows.py` | Running commands, the Repowise client, and reading workflow files as data |

`deploy/charts/` holds the Helm charts, each with the proxy and health files it loads. `deploy/container/` holds what a container runs or reads.

### Python

- Target Python 3.11.4 or later. Use the standard library only. A third-party package needs a reason in the pull request and a pinned version. Read YAML by asking `yq` or the tool itself for JSON.
- Run a module from the repository root as `python3 -m tools.<area>.<name>`. Each has `main(argv) -> int`.
- Annotate every function's parameters and return type. `ruff check`, `ruff format --check` and `mypy --strict` pass with the settings in `pyproject.toml`.
- Keep deciding apart from doing. A decision is a function that takes parsed data and returns typed problems: a frozen dataclass or an enum, not a string. The code that runs `docker`, `helm` or `git` stays thin and calls it.
- Run commands through `tools.process` with an argument list. Never build a shell command by joining strings.
- An expected failure is a typed exception or a returned problem. `main` prints one line that says what failed and where, and returns non-zero. Do not print a traceback for one.
- A module that can publish, delete, start containers or contact a service outside the runner says so in its first line. Only a workflow calls a write command.
- Clean up what a module creates, including Compose projects, clusters and temporary directories, in `try`/`finally` or a context manager. Use a unique project name and never an existing workshop, cluster context or volume.
- Its tests follow [the testing guide](testing.md), including [values, not text](testing.md#assert-on-values-not-text): assert the typed problem, the exit status or the files written, not captured output. Unit tests need no Docker, cluster or network.

### Shell

- Start with `#!/bin/sh` and `set -eu`. The `scripts` check runs `sh -n` and ShellCheck on every script.
- Quote every expansion, and remove what the script creates with a `trap`.

### Ratchet

`python3 -m tools.ci.ratchet source` and `python3 -m tools.ci.ratchet clippy` hold rules that existing code does not meet yet. [The budget](../../tools/ci/ratchet.txt) lists, per rule and file, how many are allowed. An entry may only go down.

| Rule | Counts | Limit |
| --- | --- | --- |
| `lines` | Lines in a source file | The [file limits](code-structure.md#limits) |
| `text-assert` | Assertions that search text ([values, not text](testing.md#assert-on-values-not-text)) | 0 |
| `as-unknown-as` | `as unknown as` in production web code | 0 |
| `raw-color` | Each fixed color in an element style, including in a gradient, shadow, custom property or fallback | 0 |
| `raw-type` | Each `font`, `font-size`, `font-weight`, `line-height` or `font-family` declaration that sets its own type | 0 |
| `raw-spacing` | Each nonzero literal length in padding, margin or gap, including physical and logical forms, row and column gaps and the `grid-` gap aliases | 0 |
| `raw-radius` | Each nonzero literal length in `border-radius` or a physical or logical corner radius | 0 |
| `clippy::…` | Clippy lints the [Rust guide](rust.md) names, on production code: `unwrap_used`, `panic`, `todo`, `unimplemented`, `dbg_macro`, `print_stdout`, `print_stderr`, the four lossy cast lints, `map_err_ignore`, `allow_attributes` and `allow_attributes_without_reason` | 0 |

- When a rule is introduced, budget its existing deviations once ([ADR 0031](../adr/0031-figma-source-of-truth.md)). After that, a file over a limit with no entry fails. Fix the code.
- A file above its entry fails. A file below its entry also fails until the entry is lowered, so the budget cannot hold slack. `--update` lowers and removes entries; it never raises one.
- `text-assert` matches by pattern. A line that is one of the two cases the testing guide allows carries a comment with `allow-text-assert:` and the reason.

The [component budget](../../e2e/apps/figma/ratchet.txt) is separate from source counts.
Each line records one Lit usage, Figma master, variant, part and property, then `design -> actual`.
The [owner suites](testing.md#component-mappings) reject both new differences and stale lines:
correct the implementation or remove exactly the lines it fixed. Do not regenerate a baseline.
`python3 -m tools.design.components check --base origin/main` validates the spec and rejects even
a replacement entry against the base budget. RWX uses the tested merge's first parent.

The style rules run in `source` on production CSS and the static parts of Lit `css` templates in `.ts` and `.tsx` under `apps/*/web`, `host/web` and `shared/web`. Tests and fixtures are not production styles. The [token generator](../design/figma-export.md) owns `shared/web/foundation-tokens.css` and `--bg` in `shared/web/appearance-canvas.css`. The rest of the canvas is checked.

- Use [color tokens](../design/tokens.md#color), not 3/4/6/8-digit hex, named colors or `rgb`, `rgba`, `hsl`, `hsla`, `hwb`, `lab`, `lch`, `oklab`, `oklch`, `color` or `device-cmyk` functions. `transparent`, `currentColor`, inheritance and `color-mix()` over tokens are fine. A raw input to a mix still counts. A filament color supplied by data is not a literal.
- Use `font: var(--type-body)` or another [type shorthand](../design/tokens.md#type), and `font-family: var(--font)` for the face alone. A local override can fall back to a token, as in `font: var(--heading, var(--type-headline))`. CSS-wide keywords such as `inherit` are fine. A literal shorthand or fallback counts even if it also uses a token.
- Use [spacing](../design/tokens.md#spacing) and [radius](../design/tokens.md#radius) tokens. `padding: 0.5rem 8px` counts twice even though both are 8px at the default root size. Negative lengths and literals in functions and fallbacks count too. Zero with or without a unit, percentages, `auto`, `normal`, CSS-wide keywords, custom property references and token math like `calc(var(--space-8) * 2)` are fine. These two rules do not inspect custom property definitions, sizes, offsets (`inset`, `top`, `left` and the like) or scroll padding and margins.
- For a genuinely fixed value, put `/* allow-raw-color: The label prints on white paper. */`, `/* allow-raw-type: The print spec fixes the caption size. */`, `/* allow-raw-spacing: A larger gap overflows the fixed phone tile. */` or `/* allow-raw-radius: This corner is part of the logo. */` immediately before the declaration. Give the actual reason. Only that rule on that declaration is exempt. This keeps controls around artwork subject to the same rules as other controls.

The Projects print-upload slice also has two blocking Biome plugins: compare alert or status feedback by reason and outcome, and name literal production timer delays in milliseconds. They are scoped in `biome.json`. Lint fixtures check what the rules reject, what they allow, and where they apply. Widen a plugin's scope only after fixing its findings in the new scope.

Projects discovery has a blocking ast-grep rule for literal `Duration::from_*` values passed directly to timeout calls. The pinned CLI parses Rust syntax, so comments and strings do not become findings. The rule lives under `tools/ci/ast-grep/`; it does not lint all numbers or change the ratchet budget. To run the rule and its fixtures locally after `bun install --frozen-lockfile`:

```sh
bunx --no-install ast-grep test --config tools/ci/ast-grep/sgconfig.yml --skip-snapshot-tests
bunx --no-install ast-grep scan --config tools/ci/ast-grep/sgconfig.yml apps/projects/service/src/discover
```

## Writing workflows

- **No logic in YAML.** A `run:` step calls a script that has tests. Keep an inline step to a few commands. Test both success and failure, including any inline logic.
- **Test what a workflow does, not its text.** Evaluate the condition or run the step with each input that matters. Do not assert that a YAML value contains an expression.
- **Pin every action to a commit SHA**, with the release in a comment. Pin tool versions the same way.
- **Least privilege.** Set `permissions` on every workflow and widen it per job. A job that needs no token uses `permissions: {}`.
- **Pull requests only read.** A pull request never writes a cache, publishes an image or package, or receives a secret. Do not use `pull_request_target`.
- **Secrets stay out of logs and arguments.** Prefer GitHub OIDC to a stored token. Pass a secret through `env`, never in a command line or an artifact.
- **Every required task counts.** Test which inputs select it. Do not allow failure or cancellation to count as success.
- **Cancel superseded runs** with a `concurrency` group per pull request. Do not cancel a run that publishes.
- **Publishing is separate and explicit.** Only the publish workflow writes to a registry, only from a protected tag, and each step requires the one before it. Nothing deploys to a workshop, cluster or Home Assistant from CI.
- **A check is never weakened to land a change.** Do not lower a threshold, add `continue-on-error`, skip a job or suppress a finding. Fix the cause.

## What review rejects

- Tooling in TypeScript, tooling outside `tools/`, or Python used to test product behavior.
- A shell script with logic that could run on a runner, or a new entry or a raised count in the budget for an existing ratchet rule.
- Logic in a workflow step with no test that runs it.
- A test that reads a workflow, Dockerfile or script as text and searches it.
- An action or tool referenced by a tag or branch.
- A workflow without `permissions`, or a pull request job that writes a cache, publishes or reads a secret.
- A check that the planner cannot select.
- A script that can reach a live printer, Home Assistant, cluster or registry without being told to by a workflow input.

## Today

`main` requires [RWX: Prism3D](#rwx-primary-check) from RWX Integration, plus attribution and
Semgrep from GitHub Actions and the [Visual review published](#visual-review) receipt. RWX
runs the PR matrix and enforces coverage. Actions
[publishes Main coverage](#main-publication-on-actions).

`main` requires the separate `Check PR and commit attribution` check. It runs on PR opens, reopens, edits and pushes. It flags common agent credits and signatures in the description and commits unique to the PR, skipping fenced code examples. Keep human co-author trailers and factual notes about tools used for validation. [CodeRabbit reviews](#selective-coderabbit-reviews) leave the PR description alone.

The [RWX planner](../../tools/ci/rwx.py) selects tasks from the tested merge. For `scripts`,
`lint` and `package`, [check inputs](../../tools/ci/check_inputs.py) map paths to checks and
[check steps](../../tools/ci/check_steps.py) define the commands in execution order.
The [runner](../../tools/ci/rwx_checks.py) prepares dependencies and stops at the first failure.
Use `python3 -m tools.ci.local_plan` to preview PR tasks without installers or the Main baseline.

- `selection`: selects checks before setting up any application toolchain. `migrations` checks migration numbers across the checkout when migration inputs or the validator change. `docs` checks [what the docs point at](#docs-check) when a Markdown file, the justfile or a `package.json` changes
- `scripts`: selected shell syntax and ShellCheck, Ruff/mypy and tests for Python tooling, the source [ratchet](#ratchet), and the check that the design tokens are [generated from the Figma export](../design/figma-export.md)
- `package`: only the applicable [package checks](#package-checks): Workshop or Filament Compose and Helm, Tailscale, the catalog override build, Projects Storage boundaries, and private SearXNG transport. No job runs the telemetry check or the Helm sandbox
- `lint`: actionlint, scoped Biome using the one root configuration, behavioral test tooling and type checking, the Filament and Spoolman API document checks, and ast-grep's named timeout and [data-owner query checks](owner-queries.md). Each step runs on its own inputs
- `rust-lint` and `rust-<lane>`: selected packages' formatting, Clippy and [ratchet](#ratchet) run alongside owner and integration Rust jobs. `coverage` combines their selected LLVM coverage inputs.
- `web-<owner>` and `web-release`: each selected owner runs its own element tests and each selected app builds its own publication. The shared release job keeps the TypeScript, Lit and dependency checks, release and bare-host builds, and all release-artifact assertions, including Printers-only. It runs the Lit build-gate negative controls on changes to Filament (their fixture app) and when web composition is selected.
- `browser-<app>`: the selected real app UI and any publication conformance in isolated Chromium, without Compose. Filament also checks manual placement in the reusable bare host
- `visual-report`: [compare web changes](#visual-changes) with the exact main commit the pull request was tested against
- `image-*`: build the [selected sandbox images](#rwx-image-builds) after selection, in parallel with owner checks.
- `<suite>-<engine>`: [real owner suites](#browser-sandboxes) for Printers, Filament and Projects and the [composed Workshop](../../e2e/composed.md), each on SQLite and PostgreSQL. Each selected suite and engine starts in its own job after its image dependencies succeed. The [wider release suites](#temporary-local-only-e2e) remain local
- `screenshots`: capture [documentation screenshots](#documentation-screenshots) in a fresh SQLite Workshop and report stale images.
- `semgrep/ci`: the organization's Semgrep Code and Supply Chain rules. `main` requires it. The organization's Semgrep policy decides which findings block: critical, high and medium severity findings from high-confidence rules, and malicious dependencies. A second policy comments on every other finding a pull request introduces without failing the check. The same-repository job skips Dependabot pull requests, which GitHub counts as a pass. The [fork workflow](#fork-pull-requests) publishes the required check separately.

Only scans of `refs/heads/main` publish GitHub issues. Semgrep scans every push to `main` (including merges), on the daily schedule, and on manual runs. Manual runs on other branches and pull request scans never publish issues. The publisher files high and critical Semgrep Code security findings, including legacy `ERROR` findings as high, and Supply Chain vulnerabilities marked blocking in Semgrep's final scan output. It creates issues of type **Bug** with `semgrep` and a severity label.

Each Code issue gives the repository path, line range, scanned commit, and Semgrep explanation. It includes confidence, vulnerability class, CWE IDs and OWASP categories when Semgrep reports them. It shows a short excerpt from the matching Git blob rather than linking to the code or copying Semgrep's raw snippet or dataflow trace. A dependency issue instead shows the lockfile, package, installed version, advisory and any fixed versions Semgrep reports. Secret findings are not published.

Code issues are deduplicated by Semgrep fingerprint; dependency issues by ecosystem, package and advisory, independent of the lockfile or installed version. A closed issue with the `semgrep` label still counts; reopen it if the finding needs attention again. The issue job can run after a scan fails for blocking findings, without changing the `semgrep/ci` result. Only the publisher has GitHub issue write permission.

Semgrep Guardian scans each file an agent writes, but with a smaller rule set than `semgrep/ci`. `.semgrep/guardian-rules/` holds repository rules that copy the CI rules this repository has tripped, so an agent sees them before pushing. When `semgrep/ci` raises a new rule here, add a copy there.

Spectral's ruleset bundler pins `@rollup/plugin-commonjs` 22, which brings in vulnerable `glob` 7. The root `package.json` overrides the plugin to version 28, which supports Spectral's Rollup 2 without `glob`. Remove the override when the bundler no longer needs it and check both rulesets with `bun run api:lint`.

Astro's SVG optimizer uses `svgo` 4 and `css-select` 6, which requests `domutils` 3.
The root override pins `domutils` 4.1.2 for CVE-2026-145164 and CVE-2026-145165.
Remove it when `bun why domutils` shows only patched versions (4.1.0 or newer) without
the override. Check `bun audit`, `bun run build:site` and `bun test site/__tests__`.

Run `python3 -m tools.ci.migration_numbers` from the repository root to check the full checkout, including migrations already on `main` after you update your branch. [Filament](../../apps/filament/service/migrations/README.md) keeps matching versions across two independent engine histories. If two files in one history collide, renumber only the new, unshipped migration. This check does not replace the database tests.

Documentation-only changes run selection without application lint, builds, tests, catalog, packaging or coverage.
Independent policy workflows are not part of this selector. Selection uses both paths of a rename.

| Tested-merge input | Evidence selected |
| --- | --- |
| Private Printers service implementation | Printers' `printer-service` checks, the separate `prism3d` Rust harness, and Filament's targeted Machines peer test. Also run isolated Printers Chromium, both Printers owner engines and the composed Workshop. No independent Filament or Projects checks. |
| Rust owner test only | Its owner lane, not a browser or new peer lane. Bundle tests use the `prism3d` harness. |
| Private Filament or Projects service implementation | The corresponding Rust owner, `prism3d` integration harness, isolated Chromium, both real owner engines and the composed Workshop. No unrelated owner E2E. |
| Private app web implementation | That app's Biome paths, web tests/build and existing Chromium; keep the composed release and Workshop checks. Printers, Filament and Projects each select their own real pair. Settings and Production retain their existing isolated browser evidence, not standalone service E2E lanes. |
| Standalone `*.owner.browser.ts` or owner-only overlay | Both real engines of that owner, not the composed Workshop or the bare app browsers. A fixture-only edit in `e2e/apps/printers/` still selects just the isolated browser. |
| Versioned in-process port or published browser manifest | The contract tests and the owner/readers from [`browser_apps.py`](../../tools/ci/browser_apps.py), or the web/browser owners derived from publication `uses`. Also run the applicable combined checks. |
| Storage, Host or shared build input | Keep direct runtime consumers (e.g. Storage links into Filament and Projects). Shared language inputs such as `Cargo.lock`, `shared/web`, or `bun.lock` fan out within that language plus composition. |
| API docs/adapter, migration, shell, tooling or package inputs | Select the applicable steps from [`check_inputs.py`](../../tools/ci/check_inputs.py). For example, `deploy/compose/filament.settings.yaml` selects the Filament package check; prose in its guide does not. |
| Rust runner or Rust coverage setup | All Rust owners, including the combined Rust harness, and coverage. No browser, package or web jobs. |
| Web owner runner, Lit build checks or web LCOV tooling | Web owners, the shared release build and coverage. No Rust, browser or package jobs. |
| Shared coverage tooling, publishing action, Main coverage workflow or `codecov.yml` | Both languages' coverage producers and coverage, without browsers or packages. |
| `tools/e2e/sandbox.py` | All six owner jobs and the composed Workshop, not the app browsers that run Playwright directly. Changes to Python tests of the sandbox or coverage tools run tooling tests, not the suites those tools manage. |
| RWX planner, selector or check definitions | Exercise all jobs together. Unknown build inputs, unknown contract modules and empty diffs also select all checks, with a diagnostic. |

Selections combine across the whole PR. The applicable tooling checks still run in each case.
Selection never queries Codecov. A late Main report cannot add unrelated lint, builds or tests.

The Rust peer lane supplements its provider without claiming an independent owner run. The Filament
`printers` executable uses the real `MaterialsPort`, `PlacementPort` and Machines database; the bundle's
`bambu::usage_feed` proves durable consumption by Filament. Other linked Filament executables still run
when Filament is selected. Production keeps the Projects `library` executable because it owns the
protected-input tests against real Production; the executable also contains non-peer tests. If the peer
owner is already selected, its independent lane provides the same executable without a duplicate run.

Suite selection and whole-file coverage compare the first parent of GitHub's PR merge commit with the tested merge tree. The merge's second parent must match the PR head SHA. The event payload's base SHA can be older than the merge's first parent; it is not a comparison input.

### Selective CodeRabbit reviews

CodeRabbit is advisory, not a required check. After [local preflight](#local-preflight),
push the changes together and add `review:deep` to the non-draft PR targeting
`main` when it is ready for feedback. From the PR branch, run `gh pr edit --add-label review:deep`.
Choose by the risk of the **whole diff**, not the issue, file count or last commit.

- Request review for changes to permissions, equipment commands, persistent
  data, migrations, storage, concurrency, recovery, shared contracts, external
  integrations or release security.
- Use judgment for complex UI state, refactors, test infrastructure, packaging
  and CI. For example, a stale response that can reveal another profile's data
  merits review; a spacing correction does not.
- Normally skip prose, generated output, visual polish, mechanical renames,
  routine dependency bumps and straightforward test additions. A risky change
  in the same PR still qualifies.

The [repository configuration](../../.coderabbit.yaml) uses a positive label to
[opt in](https://docs.coderabbit.ai/pr-reviews/when-reviews-run) with automatic
reviews otherwise off. Leave the label in place. Later pushes do not request
another review. Only if a follow-up materially changes correctness or safety,
comment `@coderabbitai review` once for the changes since the last review.
Check the actual review on the relevant commit: a [rate-limited review](https://docs.coderabbit.ai/management/rate-limits)
can have a passing status without reviewing anything.

[Reviewer guidance](../../REVIEW.md) focuses on defects rather than style.
The file exclusions remove generated token outputs and the upstream Spoolman
reference, not tests or migrations. To diagnose unexpected behavior, comment
`@coderabbitai configuration` and check the resolved settings and their sources,
including any organization or workspace overrides.

## Public site and release delivery

The Bun workspace includes `site/` but the app builds don't import it. With Node 24.22.1
and Bun 1.4.4, run from the root:

```sh
bun install --frozen-lockfile
bun run check:site
bun run build:site
bun test site/__tests__
```

RWX runs those checks via the [lint steps](../../tools/ci/check_steps.py)
on [site inputs](../../tools/ci/check_inputs.py), including help, manifests, shared styles,
the full release's sidebar order and both Filament OpenAPI documents. The developer
reference builds one page per operation under `/developers/api/{api}/{operationId}/`.
References must resolve within the document; the build never fetches schemas.
Astro consumes the [shared converter](../adr/0030-help-and-published-docs.md)
and checks the generated HTML for broken local destinations, fragments, images and links to
repository files. It doesn't crawl the internet. Pagefind indexes only marked docs and
developer bodies. Searches from Docs and Developers default to their own Pagefind filter;
the results page can switch areas or show all results. Keep recovery and search pages out of
the index. Serve `site/dist/` as the origin root, including `pagefind/` and the top-level
`404.html` that prevents Pages from falling back to the homepage for unknown paths. There is
no server process, client framework or external search service. `site/src/` isn't an app
coverage owner. Run the [browser tests](testing.md#which-suite-proves-it) on the same output.

While editing, `just site` (`bun run --cwd site dev`) serves the pages with live reload. Search
needs the Pagefind index, which only a build writes: `just site-preview` builds the site and
serves `site/dist/` with search.

The product page builds **before the beta** by default. To check the launch layout,
run `PRISM3D_SITE_STAGE=beta bun run build:site` and
`(cd e2e && PRISM3D_SITE_STAGE=beta bunx playwright test -c site.config.ts)`.
The site tests exercise both stages. The switch changes the product page and navigation,
not what is available to install. Standalone Printers stays marked coming soon until its
own package is verified, separately from the workshop's printer support.

Keep the Install tabs at **coming soon** until the beta ships installable files.
For a production beta build, [the staging step](../../tools/release/site.py) checks
the event tag and SHA against the newest immutable release on its channel. It rejects
alpha, development and RC packages, drafts and missing or inconsistent evidence.
It reconstructs the product matrix from the released artifacts, verifies each
Compose archive against its digest and reads just the product's base file. It
never executes examples or unpacks a release into the checkout.

Before a product's first eligible release, #858 supplies
`site/install/<product>/instructions.json` at **that product's source commit**.
Use `workshop` or `filament` as the product. Each file has four non-empty string fields:
`requirements`, `start` (commands referencing that product's versioned Compose
download URL), `open` and `helm` (commands referencing its OCI chart and exact
version). Keep prose free of release labels. Test the commands against the actual
packages, including overlays. Never substitute a development Compose file. A
standalone-only release reads the Workshop instructions from its original SHA.
The existing `site/*` CI selection includes these inputs.

`PRISM3D_SITE_GUIDES` points at the staged JSON outside the checkout. Astro reads
it without credentials or network access. Commands and package versions remain
literal, copyable and outside the search index. Unavailable standalone products
and Home Assistant stay marked coming soon. Pages previews and the pre-beta build
ignore the input. For an **offline layout test only**, from the repository root:

```sh
(
  export PRISM3D_SITE_STAGE=beta PRISM3D_SITE_VERSION=v2027.1.0-beta.2
  export PRISM3D_SITE_GUIDES="$PWD/site/__tests__/fixtures/guides.json"
  bun run build:site && (cd e2e && bunx playwright test -c site.config.ts)
)
bun run build:site
```

This synthetic input does not prove beta readiness and is never selected by
the deployment workflow. The site version is the build identity; use each
product's release for its package commands. Installed Help remains authoritative.

### Documentation screenshots

From the repository root, run `sh e2e/run-screenshots.sh --write` to refresh the product
page and bundled Help together. Review the changed PNGs before committing them. Omit
`--write` to check without updating anything. Both commands leave the fresh captures in
`e2e/test-results/screenshots/`. Use Bun, Python and Docker Compose as for the other
[browser sandboxes](#browser-sandboxes). Docker must support Linux amd64 containers
(emulation on ARM). The [browser image](../../e2e/screenshots.yaml) pins Chromium and its
fonts; update it with the Playwright version in `e2e/package.json`.

The [capture suite](../../e2e/site.capture.ts) starts with an empty workshop and the
sandbox identity provider. Never point it at an existing installation. It uses no live
printer, account or project. The [product page placeholders](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2/?node-id=1175-149)
name the same screens before and from the beta. Each has light and dark captures
from 1066 × 800 desk and 390 × 800 phone viewports. Cards are cropped to their
content. The clock and displayed spool codes are fixed. Don't illustrate a screen
that doesn't exist.

| Capture | Product filename prefix | Desk slot | Phone slot |
| --- | --- | --- | --- |
| Printers overview | `printers` | 533 × 400 | 350 × 220 |
| Atlas job card | `detail` | 219 × 170 | 304 × 150 |
| Workshop Matte spool group | `spools` | 219 × 170 | 304 × 150 |

The [destination list](../../tools/e2e/screenshots.py) also publishes the same light
desk job card in Printers Help, the branched revision map in Projects Help and the PDF
label controls in Filament Help. The label's real preview is checked first. Only its
printed bitmap uses a [renderer fixture](../../e2e/site.capture.label.ts) with an example
QR destination, never a random spool code or the sandbox's temporary port.

CI runs `screenshots` alongside the composed Workshop checks and when a capture input
or published PNG changes. A missing or different published file produces a warning
listing the paths to review, not a visual regression failure. A failed browser run or
incomplete capture set is an error. Only a complete local `--write` run replaces assets.

### Selective alpha releases

Follow the [maintainer instructions](../../deploy/alpha/README.md#review-a-release-without-publishing)
to review a release on a clean checkout. The [planner](../../tools/release/plan.py)
reads Git history and immutable GitHub releases. It does not write to either.
Use a complete clone with tags. Publication is limited to approved alpha tags
under [ADR 0032](../adr/0032-product-releases.md).

- **Version:** tags, including failed attempts, reserve numbers. Continue the current
  monthly revision or begin a later one if the previous stage closed it. Each stage
  has a separate counter; stable closes the line. A maintenance release can take a
  pending revision, in which case replan the candidate. Other channels have no
  supported publication history yet; never borrow alpha baselines for them.
- **Baseline:** the first calendar release checks the original alpha's actual assets,
  checksum file, digest evidence and Git source, then rebuilds the current set. Later
  plans reconstruct the last release containing each unit's downloads and check it
  against the newest verified `release.json`. Drafts and unpublished tags are not
  successful baselines. Missing, mutable or inconsistent evidence stops planning.
- **Impact:** compare each unit's source with the selected commit, counting renames
  as removals and additions. [Release inputs](../../tools/release/impact.py) include
  bundled Help, manifest consumers, contract readers and shipping files, not the
  set of tests CI selected. A Filament inventory change updates Workshop and
  Filament. `compose.filament.yaml` updates only Filament. The Workshop includes
  its USB image and Projects backing service, not a standalone Projects release.
  The optional Postgres chart is separate; a change to it includes both consumers.
- **Review:** use `--include workshop` or `--include filament` to force inclusion.
  `--exclude 'filament=reason'` requires a recorded reason and owner approval;
  it cannot drop a consumer of a shared chart change. Unknown inputs block the
  plan until classified or acknowledged with `--review-unknown 'reason'`, which
  selects the full set. Use the same options for the human and JSON plans.
- **Approval:** the authorized owner approves the exact plan in the protected tag
  annotation. Each [publishing job](../../.github/workflows/publish.yml) reconstructs
  it from the tagged source, all other tags and fresh release history. A changed
  SHA, version, baseline or selection stops the run. A lightweight tag is not approval.

`release.json` schema 1 records the UTC verification date (`verified_on`), tag, channel,
source SHA and all four products. Use GitHub's `published_at` for the actual publication
time. Updated entries include distributions, versioned OCI references and digests,
download URLs and checksums, and the reviewed fresh-install, backup and recovery
requirements. Unchanged entries retain those values from the original release.
Unavailable products have only a status. `support.postgres` describes the optional
chart. `digests.json` and `SHA256SUMS` describe **only this tag's** new artifacts.

**Recovery:** anonymous verification of both image architectures, signatures and charts
precedes manifest creation. The promotion job checks the manifest and every selected
image's own tag history before moving the first alias. Re-run failed jobs with the
same artifacts; do not rebuild or replace a published version. A retry after a partial
alias update can reapply the same digests. If promotion succeeds but announcement
fails, the aliases may already have moved. A retry uploads only missing assets to
the matching workflow draft and accepts an already published exact match. It stops
on any conflicting asset or unexpected draft. Finish the same run before starting
another: a carried image's `alpha` alias must still match its published digest.
If a newer plan is needed, explicitly include any product with a divergent alias.
Only an immutable published release
advances the planner's baseline. If history or artifacts no longer match, stop and
review a new plan rather than moving a protected tag or an alias backwards.

### Product release consumers

The GitHub announcement is generated from the protected plan's **reviewed product
changes** and `release.json`, not a commit log. Check the
[notes input](../../deploy/alpha/README.md#review-a-release-without-publishing) and
the full upgrade declarations before tagging. The public site has a separate
curation policy below. For Supervisor metadata, follow the
[offline App staging rules](home-assistant-releases.md); this does not create an App.

The [operator comparison](../../deploy/alpha/README.md#compare-an-installation-with-its-published-release)
is an explicit one-shot action from a checkout. It reads release metadata with `gh`,
not application credentials or an installed database. Only a newer product on the
same channel qualifies. A skipped version does not trigger a notice; someone who
missed an actual product update gets its original tag and guidance. Ignore website
changes, other products and unreleased tags. Never treat a failed check as current.

**Manual in-app checks** are separate from the operator tool. The two local Host
builds take their version and publication flag from the same Bake arguments as
About. A source build cannot infer a release from `Cargo.toml`. In Settings →
General only a local Admin can opt in and request a check. Supervisor manages App
updates. [About](../design/README.md#the-screen) never checks or changes its
installed-version line.

Every check requests the same
[GitHub Releases page](https://api.github.com/repos/prism3d-app/prism3d/releases?per_page=100)
from the server, without a login, proxy, redirects or follow-up asset requests.
GitHub sees the server's network address. No installation identifiers are sent.
To make that single request sufficient, the publisher appends the canonical
`release.json` bytes as a base64 HTML comment to the reviewed release notes.
The Host verifies the bytes against the uploaded asset's SHA-256 digest in the
immutable release metadata and compares the installed product and channel locally.
Missing or unverifiable history is a failed check, not permission to infer a
version or retry on a timer. The release-tooling and Rust tests share a
[standalone-only fixture](../../host/service/tests/fixtures/filament-release.json).

The Host stores consent and a version-specific result, never the whole feed.
An unsuccessful check preserves the last successful result. After seven days
the result is stale. Turning off clears it; a late response cannot restore it.
No update request runs on startup, opt-in or page load. No check installs software.

### Curate public release notes

`/docs/release-notes/` reads only [`site/src/release-notes.json`](../../site/src/release-notes.json).
Keep the array empty until there is verified public material for the beta. Neither a stage
switch nor a prerelease tag creates an entry. The site builds from the tagged commit, so
review the release candidate’s changes and packaged files with the release owner **before
tagging**. Include the approved notes in the release commit, not in a later edit to the
GitHub release. Prepend one object for each eligible release:

- `tag`: the exact release tag for review, not displayed on the page.
- `date`: the release’s UTC publication date as `YYYY-MM-DD`.
- `changes`: a nonempty list of plain-text, user-facing changes. No alpha labels,
  beta version numbers, URLs or raw GitHub changelog.

Run the site checks above and compare the built dates and bullets with the source.
Record the source and the comparison in the pull request.
If the release date or contents change, correct the entry before tagging.
The build never queries GitHub. The page belongs to the site, not the installed Help index.

### Owner opt-in: production

[Publish release site](../../.github/workflows/site.yml) is **off by default**. Merging code
doesn't provision Pages or deploy the public site. The repository owner must approve and complete
these steps before the first public release:

1. Use the **Direct Upload** Cloudflare Pages project `prism3d-live`, production branch
   `main`, with no Git integration. `main` is the Pages branch label, not a Git push
   trigger. GitHub Actions uploads the build; no manual file upload is needed.
2. Protect all release tags against untrusted creation, movement and deletion. Create the
   GitHub environment `site-production`, allow only protected release tags and require a
   trusted reviewer. Configure `CLOUDFLARE_ACCOUNT_ID` and `PAGES_PROJECT` (`prism3d-live`) as environment
   variables. Store `CLOUDFLARE_API_TOKEN` **only** as a secret of that environment. Limit
   the token to Cloudflare Pages Edit on the target account; grant no DNS or zone access.
   Do not put it in a build, preview, PR, repository file or command line.
3. Set the **repository variable** `SITE_PUBLISH` to `true` last. Leave it unset or set it
   to `false` to disable future runs. This does not enable package publishing.

#### Beta launch checklist

- [ ] Verify the candidate's packages and [Install guides](https://github.com/prism3d-app/prism3d/issues/858)
  for each shipping product, then check the [release notes](https://github.com/prism3d-app/prism3d/issues/866).
- [ ] Build and test the beta layout as above. With release-owner approval, set the GitHub
  **repository variable** `PRISM3D_SITE_STAGE` to `beta` before publishing the first eligible release.
  Leave it unset for pre-beta. The tag, `SITE_PUBLISH` and preview settings do not select a stage.
- [ ] Review the built artifact before approving `site-production`: verify available products,
  installation links, version and date. After deployment check the public sitemap and a missing
  docs path (HTTP 404). Changing the variable affects future builds only, not an existing artifact.

#### Release verification

The `release: published` event covers releases and prereleases, not drafts. An alpha created
by `github.token` doesn't trigger another workflow, so [Publish public packages](../../.github/workflows/publish.yml)
also calls this same workflow after `prerelease` succeeds. Neither path runs on merges.
The unprivileged build checks the release exists, is published, and its tag still names
the event commit on `origin/main`. Only that commit is built. The build passes the verified
tag as `PRISM3D_SITE_VERSION` for the site footer, alongside the UTC build date. Untagged
local builds omit the version line. After tests pass, the build adds `release-<run ID>.txt`
with the public commit SHA and build attempt to the static artifact.

The alpha caller must [pass the environment secret by name](https://docs.github.com/en/actions/how-tos/reuse-automations/reuse-workflows#using-inputs-and-secrets-in-a-reusable-workflow).
Without that mapping GitHub supplies an empty value even after deployment approval.
Keep the token only in `site-production`; do not copy it to repository secrets or
use `secrets: inherit`. The required input checks the mapping, not the value, so
the deployment step still refuses an empty token before running Wrangler.

The separate deployment runner never checks out the repository or runs the artifact.
It downloads the same run's static output by SHA, verifies its digest, requires the
production project `prism3d-live` and the marker, rejects a Pages worker, and gives the
token only to the pinned Wrangler invocation. No PR artifact is accepted.

Wrangler can exit successfully without confirming that Pages finished deploying.
A separate step without credentials fetches the marker from `https://prism3d.app/`
and compares it byte for byte with the approved artifact. It retries HTTP failures
and oversized responses, including a previous site's HTML fallback. A different build
attempt or commit fails the check, even if the server answered 200.

#### Site-only corrections (design, not an enabled trigger)

Keep corrections separate from publishing. A future manual workflow would be
restricted to the protected default branch, with `contents: read` only. Require
a reviewed site commit and the current published release tag and manifest digest.
Compare the site commit to the last approved site source, allowing site-only
content corrections and rejecting edits to package inputs, manifests, installation
commands, release history or workflows. Re-stage the same immutable release
inventory and reject any changed product references or availability. Identify
the site by the correction commit, not a new product version.

Build without deployment credentials. Before promotion, recheck the pinned
baseline under the same release-site concurrency group, then require the existing
`site-production` approval, same-run artifact digest, static output and public
marker checks. If another release has overtaken it, discard the correction and
rebuild against the new baseline. No tag creation, registry access, release editing,
package workflow invocation, preview credentials or preview artifact reuse. Until
the owner authorizes this path, only the existing release triggers may deploy.

For the first approved release, record the tag, SHA, Actions run and previous Pages
deployment before approving `site-production`. After confirmation, check the public
footer, open a docs deep link, and follow a local search result. Confirm the preview
still requires Access. Record the results in [#838](https://github.com/prism3d-app/prism3d/issues/838).

If the build fails, the deploy job does not run. No step deletes or rolls back a
deployment. An upload or confirmation failure is **not** proof that production stayed
on the old build. Check the canonical production deployment and its SHA in Pages, then
check the public domain before retrying. If the expected build is already live, investigate
the failed check instead of redeploying blindly. Never retry an older release over a
newer one. The artifact expires after one day; repeat the build if it has expired.

### Private development preview

`preview.prism3d.app` is one review site, not a deployment per PR. Use the Git-connected
Pages project `prism3d` with repository access limited to `prism3d-app/prism3d`. In
[branch control](https://developers.cloudflare.com/pages/configuration/branch-build-controls/),
set preview branches to **None** and disable PR comments. Pages calls `main` this project's
**production branch**. Keep its automatic deployments off until access is verified.
Use the repository root, Node and Bun versions above, `SKIP_DEPENDENCY_INSTALL=true`,
`bun install --frozen-lockfile && bun run build:site` and output `site/dist`. Watch at
least the `site` inputs in [the selector](../../tools/ci/check_inputs.py). No production
credentials, build secrets or bindings belong here.

1. Create the **Prism3D Reviewers** [Access rule group](https://developers.cloudflare.com/cloudflare-one/access-controls/policies/groups/)
   with explicit email addresses. Attach a reusable Allow policy for that group to each
   preview hostname, with a seven-day session. Use [one-time PIN](https://developers.cloudflare.com/cloudflare-one/integrations/identity-providers/one-time-pin/)
   for login, not as the allowlist. Do not grant everyone who can receive a PIN access.
2. Protect both `prism3d.pages.dev` and `*.prism3d.pages.dev` using
   [Cloudflare's Pages Access procedure](https://developers.cloudflare.com/pages/platform/known-issues/).
   The built-in preview switch alone covers only the wildcard. Previously published
   branch and commit addresses can remain reachable even after branch builds stop.
3. With the owner, attach `preview.prism3d.app` to `prism3d`, then protect that exact
   hostname with Access. Pages must validate the custom domain before Access is applied.
   Coordinate this step while the existing content is still public. Do not broaden the
   rule to the public release site. Keep the bare `prism3d.pages.dev` protected or
   redirect it to the protected custom hostname, preserving path and query.
4. Confirm signed-out and unlisted visitors cannot read the site, images or search index
   on any of these hosts, including an old deployment URL. Check an approved email can
   sign in, follow a deep link and search. Then enable automatic **production branch**
   deployments on `prism3d` only. Check a site PR does not deploy and a watched merge
   updates the private preview without changing `prism3d-live`. If a check fails, pause
   builds and keep Access in place. Pausing builds does not hide existing deployments.

Pages sets `CF_PAGES=1` and `CF_PAGES_COMMIT_SHA` at build time. These select the
development notice, short commit, UTC build date and `X-Robots-Tag: noindex` response
header. The header discourages indexing; it is not authentication. Set
`PRISM3D_SITE_RELEASED=true` only on the preview project once the public site is live.
The public release build runs on GitHub, not in the Pages build environment. Neither
path changes the independent `PRISM3D_SITE_STAGE` availability switch.

To exercise the preview locally, use the same environment for the build and browser tests:

```sh
(
  export CF_PAGES=1 CF_PAGES_COMMIT_SHA="$(git rev-parse HEAD)"
  bun run build:site && (cd e2e && bunx playwright test -c site.config.ts)
)
```

Rebuild without those variables for the default output.

## RWX primary check

[`benchmark.yml`](../../.rwx/benchmark.yml) runs on PRs to `main`.
`RWX: Prism3D` is the whole-run status, including the uncached [coverage gate](#coverage)
when the plan selects owners. A push to `main` runs `RWX: Prism3D Main coverage` to prepare
the [coverage baseline](#required-on-rwx). There is no deployment or release trigger.
Changing the check name requires a coordinated
update to the `Protect main` ruleset; keep it bound to RWX Integration, not any status of that name.
New commits supersede older runs of the same PR, not other PRs or Main baselines.

RWX fetches the public `refs/pull/<number>/merge` at depth two. The **head** in the event must be
the merge's second parent. The [selector](../../tools/ci/changes.py) compares the
merge to its first parent without a coverage lookup. A missing or stale merge
fails selection rather than testing the branch tip. Inspect the `merge` artifact (merge, base, head)
and `selection` before comparing timings: a base update can change the tested tree.

The uncached [planner](../../tools/ci/rwx.py) emits only selected jobs. A docs-only PR runs no
application installer or test. Owner tests, lint, tooling, packages and browsers run independently
where their prerequisites permit. Web tasks include the shared runtime, manifests, lockfile and
owner files. Rust tasks still include **all Rust workspace sources** for Cargo target discovery,
plus external fixtures. Thus a Rust edit can invalidate more than one selected Rust task. RWX's
content cache can reuse successful tasks across commits; no task exports a writable tool cache to
Actions. A fresh coverage task checks selected LLVM and Bun inputs, packs owner reports and validates
them. RWX evaluates those reports directly without a PR upload credential. No PR coverage artifact crosses providers.
The [composed sandbox](#rwx-image-builds) reuses build layers, not test results.

On each tested merge, [owner evidence](../../tools/ci/rwx_evidence.py) binds the generated task
definition to the Git paths, modes and blob IDs covered by its input filters. This includes the
toolchain definition, lockfiles, test runner and fixture definitions. Engine passes share one
Rust task; changes to those passes invalidate the whole task. The job PostgreSQL and RustFS images
are digest-pinned. The shared fallback tests and Chromium test suites run fresh because their PostgreSQL
tag or system packages can move. RWX also keys the inherited tool and dependency files.

Only a successful owner command records its input fingerprint and the SHA-256 of each raw output.
The uncached coverage task checks the current plan and every restored file before combining them.
Missing, changed, extra or symlinked inputs fail the comparison. These receipts check consistency
within RWX, not the trustworthiness of a PR or its code. They are not signatures or authorization
to import artifacts into Actions. Use the current run's coverage verdict, never a cached status.

### Fork pull requests

Forks use the same RWX selection, tests and coverage gate as same-repository PRs. In
[RWX's repository settings](https://www.rwx.com/docs/open-source), enable **runs on forks** for
Prism3D and verify that fork runs cannot access privileged vaults, caches or deployment
credentials. Leave **public runs** off for rollout: it exposes new runs' tasks, logs and artifacts
to anyone with the URL and is not required for GitHub checks. An RWX
organization member must review the exact candidate, including workflow, build and dependency
changes, before starting its queued run. Repeat that review on a new head. In GitHub's
**Settings → Actions → General**, require workflow approval for **all outside collaborators**
and leave the default token read-only. Review the changes before approving Actions; that approval
does not start RWX.

The [fork Semgrep workflow](../../.github/workflows/semgrep-fork.yml) runs from the default branch.
It matches the request to an open PR using the source repository, branch and exact head. It fetches
the upstream's public merge ref without credentials. The pinned scanner then gets the AppSec
Platform token and reads the verified merge tree and lockfiles against the merge's first parent.
The scan rejects symlinks and does not install dependencies or run scripts from the fork. A
separate job publishes `semgrep/ci` on the tested merge only if GitHub still reports that merge
for the same open PR and head. Once that merge is identified, scan policy rejections are reported
as failures on it. A checkout that cannot be verified does not get a check, and a failed or
skipped scan cannot pass the gate.
The existing `semgrep.yml` job is named `Semgrep fork handoff` on forks so its skip cannot
satisfy `semgrep/ci`.

After the workflows land, verify a docs-only fork PR and a small UI fork PR from a non-member
account. Verify that GitHub recognizes attribution and RWX and both merge-scoped checks,
`semgrep/ci` and `Visual review published`, for the current PR. If the test merge changes, rerun
the request and RWX for that merge. If visual review times out waiting for approval or RWX, run it
again after RWX completes. Do not remove ruleset requirements to make the pilot pass.

### Captain results

Only the RWX test tasks install Captain (`rwx/install-captain 1.2.0`, CLI `v2.9.2`).
[RWX supplies authentication](https://www.rwx.com/docs/captain/ci-platforms/rwx); do not add a token,
vault or Actions secret. Captain uploads from RWX are included under standard pricing. The test
tasks still cost runner time, including installation, parsing and upload.
The public fetch does not run `git/clone`. The reporter supplies its `RWX_GIT_*` metadata from
the verified PR head (not the merge SHA), event branch and public repository. As with `git/clone`,
these labels do not affect cache keys. Use the same branch as the pushed head for a CLI comparison.

The [reporter](../../tools/ci/rwx_results.py) runs **after** each selected invocation, even on a
test failure. `captain run` checks a completed file, never runs a test. It writes one
`prism3d-<suite>.json` to [RWX test results](https://www.rwx.com/docs/test-results) and sends that
suite to Captain. Each invocation gets its own task link, even when multiple engines run in the same
task. There is no separate uploader on a cache hit. Attribute results on a hit to
`CacheHitFromTaskID`, not the new run. The uncached coverage comparison never reads or sends tests.

- Stable `cargo test` keeps Cargo's flags, engine passes and LLVM inputs. The
  [adapter](../../tools/ci/rust_results.py) matches `Running` headers to verified executables,
  checks each libtest summary (including ignored tests) and writes RWX v1, not nightly JSON.
  Identity includes lane, engine, package, target kind, target and full test name, never the build
  hash. `default` means the lane has no engine switch. Binary timings stay in the log. Stable
  libtest does not expose per-test timings, so durations are **null**, not a measured zero.
- Bun owner, release and release-document tests use the validated temporary JUnit before cleanup.
  Release artifacts and selected tooling tests also emit JUnit. Repeated table titles in the same
  file get declaration-order row suffixes; changing row order can change their history.
- Each Playwright invocation has its own suite and temporary JSON, including isolated apps, bare
  host, conformance projects, each `<owner>-sqlite` and `<owner>-postgres` pair, `composed-sqlite`,
  `composed-postgres` and `screenshots`.
  The normal console output, failure evidence
  and sandbox teardown remain available. Project names distinguish owner and stand-in cases.
- RWX uses `unittest-xml-reporting==3.2.0` via pipx for the workflow's unittest arguments,
  including the same discovery root and pattern. There are no pytest or Vitest lanes.

Only identity, relative file, project, outcome and measured duration go into the new report. Keep
test names public: never put credentials or private data in them. Do not upload raw XML, JSON,
captured output, failure text, session state or attachments. Missing, malformed or ambiguous results
and upload errors warn without replacing the test status. Existing checks such as Bun file selection
and LCOV validation still fail normally. No retries, quarantine or partitioning are configured.

To reproduce locally with Captain `v2.9.2` on `PATH`, **outside RWX**, add `--captain` to a
`rust_owners test` or `web_owners run` command. For example:

```sh
python3 -B -m tools.ci.web_owners release target/local-release --captain
python3 -B -m tools.ci.rwx_results unittest unittest-discover python3 -B -m unittest discover -s tools -t . -p '*_test.py'
```

Local runs use `captain parse results` only. Compare the reported test count and identity SHA-256
with the corresponding executing task's log, and `TestCount` in `rwx results RUN_ID --json`.
The digest covers sorted project, file and name triples, not timing or outcome. To roll back all
reporting, revert the integration PR. No provider or required check settings need to change.
If a test producer is green but has zero results, inspect the Captain warning on its original
execution (Production may have no Bun tests). A cache hit cannot repair a missing report.

### Reproduce a comparison

`rwx lint --warnings-as-errors .rwx/benchmark.yml` checks the definition without starting a run.
The selected checkout must contain the RWX planner. For a manual comparison, use the **tested
merge SHA** and **PR head SHA** from the same RWX `merge` artifact (first and third fields).

Only run a reviewed, trusted candidate with approval for the RWX organization and compute cost.
Use a clean, pushed checkout: `rwx run` can upload local changes, including untracked files.

```sh
rwx run .rwx/benchmark.yml --init merge-sha="$MERGE_SHA" --init head-sha="$HEAD_SHA"
```

Keep the pinned RWX compiler and Bun versions fixed. Compare cold and warm runs, a
review edit, an unrelated base update and a real dependency change. Record which tasks actually ran,
dependency versus test-result hits, time to first task, wall time, runner size and billed compute.
Use `rwx results RUN_ID --json` and `CacheHitFromTaskID` to distinguish a hit from skipped work.
Cached tasks may report the original execution's duration. Do not disable the RWX trigger while
the status is required.

## Local preflight

Fetch the base and inspect the full PR diff (`git diff --name-status origin/main...HEAD` for `main`). On every candidate, run `git diff --check origin/main...HEAD` and the [pinned Repowise check](../../AGENTS.md#before-pushing-code). Combine the rows below for mixed changes. After a base merge, check the PR's changes against the new base, not unrelated changes that already landed.

| Changed area | Local checks |
| --- | --- |
| Documentation or agent instructions | Verify links, examples and consistency with the behavior described. |
| Public site, app help or a shared docs input | After `bun install --frozen-lockfile`, run `bun run check:site`, `bun run build:site` and `bun test site/__tests__` in that order. The tests read the built site. |
| Help pages and images (`apps/*/help/`) or an app manifest | Run `bun run check:help` for the [docs contract](../adr/0030-help-and-published-docs.md) and cross-app links. Build the [owning publication](code-structure.md#publishing-help) with `bun run --cwd apps/<app>/web build`. |
| GitHub Actions or Codecov configuration | Run actionlint and the affected tooling tests. Exercise tested-merge plans for one app, a contract and shared code. Check gate success, failure, cancellation, intentional skips and missing cells or reports. |
| Dockerfile or Compose | Validate affected Compose configurations, build the affected targets and smoke-test the changed behavior. For caching, check [which builds rerun](#e2e-build-cache) and compare release binaries when they should be unchanged. |
| The Figma export, a generated token file (`shared/web/foundation-tokens.css`, `shared/web/appearance-canvas.css`, `docs/design/tokens.md`) or `tools/design/` | Run `python3 -m tools.design.tokens check`. After a new [export](../design/figma-export.md), read the diff of the generated files. |
| Tooling under `tools/` | Run `ruff check tools`, `ruff format --check tools`, `uvx mypy==2.5.0` and `python3 -B -m unittest discover -s tools -t . -p '*_test.py'`. For a shell script, run ShellCheck and the Python test that runs it. |
| Rust or web code | Run affected tests and lint checks, plus type checking for web changes. Use the [service runner](#rust-owner-checks) or `python3 -m tools.ci.web_owners run OWNER OUTPUT` to reproduce an owner lane. Collect [LCOV](#coverage) for coverage-eligible code. |
| Shared libraries, dependencies or build inputs | Check affected consumers. Widen the test selection when the impact cannot be isolated. |
| Playwright scenarios or browser behavior | Type-check and run the affected scenarios against the disposable sandbox. |
| Figma components, mappings or budget | Run `python3 -m tools.design.components check --base origin/main`, `bun test e2e/apps/__tests__` and `sh e2e/run-components.sh`. |

Changes confined to workflows, scripts or container builds do not require full local Rust, web or Playwright runs. For example, changing when coverage uploads start calls for workflow tests, not a fresh workspace LCOV report. If the same PR also changes a Rust handler, test that handler with coverage too.

### Docs check

`python3 -m tools.ci.docs` reads every tracked Markdown file and fails when:

- a relative link leads to a file or folder that is not tracked, or to a heading the target document does not have
- a `just` recipe, a `bun run` script or a `python3 -m tools.` module named in a code span or block does not exist
- a public justfile recipe is missing from the list under [Local shortcuts](#local-shortcuts)

It prints `path:line: problem` for each. A docs-only pull request runs this check and nothing else.
Renaming a heading, a recipe or a script therefore means fixing the docs that name it in the same
pull request.

The check reads the checkout only. It does not follow web links, check a path written in backticks
or run a command, so it cannot tell that a documented command still works. It skips a command that
holds a placeholder such as `apps/<app>/web`. Write `bunx` for a binary: `bun run` must name a script.

### Local shortcuts

Run `just` from anywhere in the checkout to list commands. If you use mise, the root `mise.toml`
selects the pinned version without changing your global tools. The shortcuts call the same
tools as the direct commands below; they do not pick a PR's checks or publish results.

```sh
just setup             # Check Rust and install the locked Bun workspace
just plan              # Preview CI selection for this branch and local changes
just web printers      # Biome, component tests and the Printers web build
just rust printers     # Printers service tests, without LLVM coverage
just lint-rust printers
just check printers    # All three owner checks above, not the bundle or browser suites
just rust prism3d      # Combined Rust tests
just e2e composed      # Disposable Workshop browser suite
just tools             # Python tooling tests
```

These start the apps from this checkout. They run in the foreground unless noted; stop them with Ctrl-C.

```sh
just up                # Throwaway workshop in the background, at http://localhost:8080
just logs prism3d      # Follow its logs; the setup code for the first Admin is here
just down              # Stop it and keep its data; just down -v removes the data
just filament-up       # Standalone Filament in the background, at http://localhost:18080
just filament-down     # Stop it; -v removes the data
just projects-up       # Projects test fixture in the background, at http://localhost:18085
just projects-down     # Stop it; -v removes the data
just printers-up       # Printers-only test sandbox in the background, at http://localhost:18086
just printers-down     # Stop it; -v removes the data
just dev               # Vite for the workshop release, against the service on port 8080
just dev filament      # The same for Filament (port 5174) or projects (port 5175)
just site              # prism3d.app with live reload, without search
just site-preview      # The built site with search
```

`up`, `down`, `logs` and the `filament-`, `projects-` and `printers-` recipes pass further arguments to Docker Compose, and
the `site` recipes pass them to Astro, e.g. `just site --port 4400`. Set `COMPOSE_PROJECT_NAME`
when another checkout's workshop is running. `filament-up` generates a session key unless
`FILAMENT_STANDALONE_SESSION_KEY` is set, so each start signs everyone out. `dev` rebuilds the app
publications first; run it again after changing an element. `dev`, `printers-up` and the `site`
recipes install the locked web dependencies first, so they work in a fresh checkout.

Projects and Printers have no Compose file of their own, so their recipes start the stacks the
browser suites use, under the fixed project names `prism3d-projects` and `prism3d-printers`.
Neither is an installation. `projects-up` runs Projects beside a sign-in host, with the test Inbox
and a storage root that is emptied on restart. `printers-up` builds the Printers-only web release,
then runs the workshop without Filament or Projects, with the mock Moonraker printer and the
Sandbox sign-in provider on port 19090. Set `PROJECTS_E2E_PORT`, `PRISM3D_E2E_PORT` or
`PRISM3D_E2E_MOCKS_PORT` to move a port, and keep it set for the matching `-down`.

`just plan` uses the local `origin/main` merge base and includes uncommitted work and non-ignored
new files. Fetch `origin/main` first if needed. To try specific inputs instead, pass paths relative
to the repository root, e.g. `just plan tools/ci/tests/workflow_test.py docs/README.md`.
The preview uses the same path rules as CI but does not simulate GitHub's merge or query Codecov.

Use `check` for `printers`, `filament`, `projects` or `production`. For the web-only apps use
`just web help` or `just web settings`. Rust tests use the [owner's usual database passes](#rust-owner-checks);
have Docker running for disposable databases. Web reports go to `coverage/web/<owner>/`.
`just e2e` takes a [sandbox name](#browser-sandboxes) and optional Playwright arguments,
for example `just e2e composed-postgres --grep sign-in`. Setup does not install system tools
or start services. For coverage evidence, follow [local preflight](#local-preflight).

### Local development commands

Use these broader checks when needed, not as a mandatory sequence for every push:

```sh
sh -n .agents/prepare
sh -n .agents/setup
cargo --version
rustc --version
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
bun install --frozen-lockfile
bun run test:release
bun run check:elements
```

For the bare host, run `bun install --frozen-lockfile`, `bun run test:elements` and `bun run build:bare` from the root. In `e2e/`, run `bun install --frozen-lockfile`, then `bunx playwright install chromium` if needed, and `bunx playwright test -c bare-host.filament.config.ts`. That suite serves only the Filament build and its bare host, without Compose or workshop services.

`setup` succeeds when `cargo` and `rustc` from `rust-toolchain.toml` are on `PATH`. It does not download crates.

`docker compose up` is the throwaway workshop. It uses real services, per-owner SQLite files,
and private managed local Storage, with no mocks. `e2e/run.sh` starts that same
file plus `e2e/compose.yaml`, runs Playwright, and removes the sandbox. The extra
file serves the Mock Service Worker handlers. It is not a substitute for
`cargo test`, which uses its own disposable databases and storage fixtures.

### Browser sandboxes

`e2e/run.sh`, `run-screenshots.sh`, `run-standalone.sh`, `run-projects-standalone.sh` and `run-ingress.sh` call [`tools/e2e/sandbox.py`](../../tools/e2e/sandbox.py). Any number of checkouts can run them at once beside a running workshop:

- Images build in parallel. The sandboxes then take turns, because browser tests time out when two suites run together. A waiting run says so, for up to 30 minutes, and has no containers yet.
- Each run has a new Compose project, `prism3d-e2e-<suite>-<random>`, and unused loopback ports, chosen after the images are built.
- Each run installs the locked `e2e/` dependencies and Chromium, builds this checkout's images, and removes its containers, volumes, networks and images at the end, also after a failure or an interrupt. The build cache stays, so an unchanged layer is not rebuilt. `kill -9` skips the cleanup: remove that project by name.
- When a sandbox does not start, the run prints its state and recent logs before removing it.
- Arguments go to Playwright: `sh e2e/run.sh people.spec.ts --grep "invite"`. Give two runs from the same checkout different `--output` directories. The [screenshot wrapper](#documentation-screenshots) always runs the whole capture set in its pinned browser container and accepts only `--write` locally.

`sh e2e/run-components.sh` shares the sandbox turn and uses the isolated app hosts, not Compose.
Pass owner names to narrow it, for example `sh e2e/run-components.sh printers settings`. RWX
already runs each `figma.browser.ts` with that app's browser tests. A spec or budget edit selects
all five mapped apps. This check needs neither a Figma account nor a rendered image.

For the real Printers suite, build the Printers and Settings publications and the Printers-only Host
once. Run the same Playwright cases twice with separate disposable databases and the USB test pattern:

```sh
bun install --frozen-lockfile
python3 -m tools.e2e.hosted printers-web
export PRISM3D_E2E_PRINTERS_DIST="$PWD/host/web/dist-release/printers-only"
python3 -m tools.e2e.sandbox printers --engine sqlite
python3 -m tools.e2e.sandbox printers --engine postgres
```

The default is SQLite. The PostgreSQL overlay starts only the Host and Machines database servers.
Neither engine requires a physical camera, printer, Filament service or Projects service.
See the [behavior checklist](browser-coverage.md#real-printers-owner) for what these jobs prove.

For [Filament](browser-coverage.md#real-filament-owner) and [Projects](browser-coverage.md#real-projects-owner),
use the same owner configuration as the hosted jobs. Place `--engine` before Playwright options.
Omitting `--engine` selects SQLite. Without `--config owner.config.ts` the wrappers run their
original standalone login or release scenarios instead.

```sh
sh e2e/run-standalone.sh --engine sqlite --config owner.config.ts
sh e2e/run-standalone.sh --engine postgres --config owner.config.ts
sh e2e/run-projects-standalone.sh --engine sqlite --config owner.config.ts
sh e2e/run-projects-standalone.sh --engine postgres --config owner.config.ts
```

Each sandbox checks the new Admin against the private Host database. The app cases also compare
their own saved records to native rows. Filament inventory is distinct from the read-only catalog;
Projects uses a separate identity Host and managed Storage catalog. The SQLite probes mount only
the selected project volume read-only in a network-disabled Bun container. PostgreSQL probes run
read-only in the private database containers. No database ports are published.

Run `sh e2e/run-standalone.sh` from the repository root to check standalone Filament. It uses a separate Compose project and key, with one database for Host and another for Filament, then removes the sandbox. The standalone scenario uses a virtual passkey to set up the first Admin, require sign-in, invite a Member and revoke access. It also checks desktop and phone navigation, Guest and Member restrictions, Settings deep links, draft retention and the absence of requests to uninstalled services. The [test overlay](../../e2e/standalone.yaml) adds a private OpenAI-compatible fixture: the first model fails and the backup returns an invented purchase. Provider setup, model choices, review and import use the real service. Never use personal credentials or a live model in these tests.

Run `sh e2e/run-ingress.sh` for the [Home Assistant App boundary](workshop-permissions.md#home-assistant-app). This uses the same separate Host and Filament databases as standalone, plus the invoice reader and a [Supervisor fixture](../../e2e/supervisor.mjs) on a private Docker network with the documented ingress peer. Keep `172.30.32.0/28` and `localhost:18081` free. Never run this on a Home Assistant host. The fixture supplies a session cookie, replaces identity headers, serves `/info` and answers Core WebSocket commands. It can expire a session or change the Core user without refreshing the forwarded group. The browser exercises the actual Filament service, not an intercepted permissions API. This does not install or publish an App. `cargo test --locked -p filament-service --test application ingress::` also checks direct access, private AI and machine routes.

The bundled, standalone and ingress suites exercise place sensors against a private WebSocket fixture, not a live Home Assistant. For the host protocol and authorization checks, run `cargo test --locked -p prism3d --test home_assistant`, `cargo test --locked -p prism3d-home-assistant --lib` and `cargo test --locked -p filament-service --test application --test locations`. The latter also checks that bound dryer observations update without browser polling.

Run `cargo test --locked -p filament-service --lib --test locations --test application --test public_api automatic` for dryer detection. The tests replay measured power and energy, move spools, resume from Postgres, check concurrent workers and exercise outage review, correction, discard and history. The App fixture sends real WebSocket changes; no test needs a controllable outlet.

Use the same command with `assisted` instead of `automatic` for manual timing, targets, measured temperature, duplicate prevention and reconciliation with detection. The standalone browser scenario checks a timer without Home Assistant; the App scenario attaches power readings to an existing plan and a plan to a detected run. Neither uses live equipment.

### Visual changes

Run `git fetch origin main` and `sh e2e/run-visual.sh` from the root. The command compares
that `origin/main` commit with the working tree, including uncommitted web edits. It prints
the path to `target/visual-<random>/report.json`. Keep that directory together and out of Git.
There is no baseline to approve. A difference is a successful result; a failed build or
incomplete capture is not.

The [runner](../../tools/e2e/visual.py) exports main to a temporary directory and builds each
tree with its own frozen Bun lockfile. It takes the [browser sandbox](#browser-sandboxes) turn
and runs the same Playwright scenarios and Chromium against both isolated app hosts. There is
no Compose stack or live workshop. The page uses a fixed UTC clock, bundled Figtree, reduced
motion and disabled animations. The fixtures have no cameras or updating event streams.

| Screen | Seed and element mapping |
| --- | --- |
| `fleet` | [Printers](../../e2e/apps/printers/visual.capture.ts): Atlas printing at 62%, Luna idle, printer name and search |
| `my-spools` | [Filament](../../e2e/apps/filament/visual.capture.ts): three spools, the Polymaker group and title, mounted and running-low rows |
| `library` | [Projects](../../e2e/apps/projects/visual.capture.ts): two saved projects, search and the section links |
| `project` | Projects: one project with two files, an open snapshot list and a working directory |
| `add-to-library` | Projects: the device, Inbox and saved revision choices |
| `my-designs` | Projects: two active designs and a completed one |
| `settings` | [Settings](../../e2e/apps/settings/visual.capture.ts): every General card an Admin sees, with a person, a sensor, an AI provider and a trusted proxy |
| `help` | [Help](../../e2e/apps/help/visual.capture.ts): search, contents and the General group, with fixed page titles |
| `help-article` | Help: an article with fixed text and each kind of block |

To add a screen, write it in the app's `visual.capture.ts` and list it in `APP_SCREENS` in the runner.

Each screen has two profiles: `desktop-light` (1066 × 800) and `phone-dark` (390 × 800).
These are full-page captures without release navigation. The host's own frame and sign-in page,
dialogs, the Help panel, Discover, print uploads and the settings sections that other apps
contribute are not covered, so a change that shows only there is reported as no visual change.

`report.json` version 1 has `base` (the main commit) and `changes` (empty when nothing
changed). Each changed screen and profile has `before` and `after` PNG paths relative to the
report directory, `imageChanged` and `properties`. The [comparison](../../tools/e2e/visual_report.py)
checks PNG bytes from the same lossless encoder and compares measurements independently.
An image-only change has no properties; a layout change need not move a painted pixel.
Each property change names the element, property, both values, a description and `sources`.
These source paths point to the mapped template and styles, not a transitive dependency graph.
The JSON beside each PNG records computed styles and bounding boxes in CSS pixels by stable
element ID. A missing mapped element has `null` properties. Changing the list of targets
in a scenario changes both sides of the comparison.

The local command renders both trees every time. On a pull request, [RWX](#rwx-primary-check)
selects the comparison for changes under `apps/*/web`, `host/web`, `shared/web` or to the root
`package.json` or `bun.lock`. It skips docs, unit tests and declarations. A change to a service,
an app's help pages, `site/`, browser scenarios or CI tooling alone doesn't select it, even if
the same change selects web owners or the full test matrix.

1. `visual-source` exports the tested merge's first parent, not a moving branch or the event base.
2. `visual-base` builds and renders that export. Its [RWX cache key](https://www.rwx.com/docs/caching)
   includes the base SHA, exported web files, Bun and Node installation, capture code, fixtures
   and Playwright lockfile. Ordinary candidate app edits don't invalidate it. It caches Chromium
   and its system packages **with** the captures so both renders use the same environment. It
   doesn't export a writable tool cache or need a secret.
3. `visual-report` inherits that container filesystem, verifies the base SHA and always renders
   the tested merge afresh. The task must produce the report, not an empty diff. It has no verdict.

Follow **RWX: Prism3D** on the PR head to the run. With an authenticated RWX CLI and its run ID:

```sh
rwx artifacts download "$RUN_ID" --task selection merge --output merge.txt
rwx artifacts download "$RUN_ID" --task visual-report visual-report --auto-extract --output visual-report
```

Check the `merge` tuple (tested merge, base, PR head) against the head under review and
`visual-report/report.json`'s `base`. Use only that run's directory artifact, subject to normal RWX
retention. A missing or expired artifact isn't an empty report. The `selection` artifact records
`visual=false` when no render was requested. Treat PR output as untrusted data.

#### Visual review

The [request workflow](../../.github/workflows/visual-review-request.yml) runs on PR open, reopen
and new commits to the PR. It has no token permissions, checkout or secrets. The
[reviewer](../../.github/workflows/visual-review.yml) starts from its completion or by manual
dispatch. It does not subscribe to comments or repository-wide commit statuses. Both reviewer
jobs check out `refs/heads/main` without persisted credentials. Neither checks out or runs the PR.

The read-only job identifies an open PR to `main` by its source repository, branch and exact head.
Writers serialize per PR and wait up to 45 minutes for the newest `RWX: Prism3D` status from
`rwx-integration[bot]` for that PR to go terminal. They use RWX metadata to distinguish PRs that
share a head, checking newer statuses first across up to ten pages. An unverified or pending run
does not allow fallback past it. They stop if the PR closes or its head changes.
An evidence failure after the reviewer verifies which terminal RWX run belongs to the PR can
produce a neutral advisory. If the reviewer cannot identify that run, it times out without
publishing a comment or receipt. Before rerunning the reviewer, check that RWX finished and
restore read access to its run metadata or rerun RWX for the PR.
The writer reuses the `main`-only `main-coverage` environment because it already holds
`RWX_ACCESS_TOKEN` (`run:read`). No repository-wide secret or new environment is needed.
GitHub's workflow token reads contents, issues and statuses and writes pull requests
and checks. As `github-actions[bot]`, it updates one marked conversation comment and one
**Visual review** check on GitHub's current test merge. A fail verdict is advisory. After both
writes succeed, **Visual review published** records publication on the same merge, not the shared
head. A failed publication or a different tested merge does not get a successful receipt.
GitHub checks still attach to commits, not PR conversations; if two PRs share the same test
merge SHA, verify the marked comment is present on the PR being merged.

For rollout, first land both workflows on `main`. Verify the advisory verdict, PR comment and
successful publication check on a same-repository PR. Refresh any open PRs whose current heads
don't have the new check yet, then add **Visual review published** from **GitHub Actions** to
`Protect main`'s required status checks. Don't require **Visual review** or either workflow's job.

The [reader](../../tools/ci/visual_review/evidence.py) verifies the run's repository,
definition, trigger, PR inputs, task results, merge tuple and GitHub parents. It compares
the tested merge with its exact first parent, not a moving `main`. Even when an unrelated
task failed, a successful visual task can be reviewed. Only bounded regular files are read
from the tar, in memory. The reviewer compares the report with its captures; it doesn't trust
the descriptions, extract PR paths or interpret images. This checks consistency, not the
honesty of the producer. The comment shows the advisory verdict and a table of findings by
screen and capture profile. Expand a capture to see the measurements, explanations, any
intended-change commands, and the before/after screenshot paths. Download `visual-report`
from the authenticated RWX run to open those paths; the images aren't republished.

[Rules](../../tools/ci/visual_review/rules.py), in order:

1. **Pass** for `visual=false` without a web source change, no differences, or only
   Figma-explained differences. For a changed `shared/web/figma-tokens.json`, a same-name
   token must move between the two measured values. Compare profile-specific opaque RGB for
   `color`, `background-color` and `border-color`, and text-style `font-size`, `line-height`
   (px), `font-weight` and named radii (`border-radius`, including the 999px pill).
   For `padding`, `margin` and `gap`, spacing names include their pixel size, so pair
   a single removed step with a single added one. No guesses for multiple replacements.
   Compare computed px at the default 16px root. Every changed side of a shorthand must
   match. If the old value identifies just one token and that same token moved
   somewhere else, **fail** for a contradiction, even with a code change. Shared values
   don't prove a contradiction. This is value matching, not token identity. It doesn't infer
   positions, element sizes, elliptical radii, font stacks, letter spacing or component variants.
2. **Neutral** for code: a changed file (including the old name in a rename) exactly matches
   a source hint for that element. With a picture-only change, use the hints across that
   screen and profile's mapped elements. The [optional judge](#enable-the-visual-judge)
   receives only code-explained changes. Agreement or unavailable advice keeps them
   neutral. A possible unrequested side effect makes the verdict **fail**. The judge
   can't change a classification or improve a verdict.
3. **Fail** for any other unexplained change. To mark one intended, expand its capture, copy the
   command below the finding (`/visual intended <16-hex-id>`) and post it alone in a PR comment.
   Then refresh the review with `gh workflow run visual-review.yml --ref main -f pr_number=<PR-number>`, or wait for
   the next push. Only a person with current write or admin access counts. The review credits
   them and treats just that item as neutral.
   The ID covers screen, profile, element, property and both values (both image hashes for
   picture-only differences). A reply stays effective across pushes on that PR while the
   same difference remains. It can't override a contradiction.

Fail takes precedence over neutral and pass. Unverifiable evidence (including an expired
artifact) gives **neutral** with a reason, never a clean bill of health. It still counts as
published once the check and comment are visible. Retry the workflow after recovering evidence;
a superseded request must not publish against a stale head.
If RWX didn't render files that `main` counts as visual, check whether the PR itself
changes the selector. The reviewer uses the trusted selector from `main`.

##### Enable the visual judge

By default no model runs. Before enabling it, confirm the repository can send the
data below to Anthropic and set a spending limit on the provider workspace.

The job holds no provider key. GitHub signs a short-lived token saying which repository,
branch and environment the job runs in, and Anthropic exchanges it for an access token
that expires within minutes ([workload identity federation](https://platform.claude.com/docs/en/manage-claude/workload-identity-federation)).

1. In the Claude Console, connect a workload for GitHub Actions. Make the federation
   rule match this repository and `refs/heads/main` only, and point it at a service
   account used for nothing else, in a workspace with a spending limit. A rule without
   the branch also matches pull requests from forks. Keep the rule's token lifetime
   at the Console's default of 10 minutes or at least 2 minutes. A run signs in once and
   its four attempts can take 80 seconds.

   To also limit the rule to the publish job, set its subject pattern to the job's
   subject. This repository uses GitHub's immutable subject format, which adds numeric
   IDs to the owner and repository names. Read the prefix with
   `gh api repos/prism3d-app/prism3d/actions/oidc/customization/sub` and append
   `:environment:main-coverage`. A pattern in the older `repo:owner/name:…` form
   refuses every sign-in with `match_subject_prefix`.
2. In the GitHub repository, open **Settings → Secrets and variables → Actions →
   Variables → New repository variable**. None of these is a secret:

   | Variable | Value |
   | --- | --- |
   | `VISUAL_REVIEW_PROVIDER` | `anthropic` (the only implemented provider) |
   | `VISUAL_REVIEW_MODEL` | `claude-sonnet-5-6` (also the default if empty) |
   | `VISUAL_REVIEW_FEDERATION_RULE` | The rule's ID (`fdrl_…`) |
   | `VISUAL_REVIEW_ORGANIZATION` | The Anthropic organization's ID |
   | `VISUAL_REVIEW_WORKSPACE` | The workspace's ID (`wrkspc_…`). Required if the rule covers more than one workspace. |

   Leave `RWX_ACCESS_TOKEN` in the `main-coverage` environment unchanged. The publish
   job's `id-token: write` permission lets it ask GitHub for the signed token. The RWX
   subprocess can't ask for one and doesn't receive the GitHub token.
3. Link **one** issue in this repository to the PR through GitHub's **Development**
   section or a closing keyword such as `Closes #123`. The reviewer uses GitHub's
   `closingIssuesReferences`, not arbitrary mentions or URLs in prose. It skips the
   judge and reports why for zero or multiple links, a link outside this repository,
   or unavailable context. On the next eligible push, look for **Model summary**
   beside code-explained changes in the comment and check.
4. To turn it off, delete `VISUAL_REVIEW_FEDERATION_RULE`. Reviews return to rules
   alone, with no issue lookup, sign-in or provider request. An unknown or missing
   provider, or an incomplete identity, also sends nothing.

If the comment says the model was unavailable on every PR, open the Console's workload
identity **History** tab. Anthropic answers every refused sign-in the same way and
records the reason there.

**What leaves the repository.** The [Anthropic adapter](../../tools/ci/visual_review/anthropic.py)
uses the [Messages API](https://platform.claude.com/docs/en/build-with-claude/vision)
over HTTPS without tools or redirects. The access token is only in the authentication header.
Each request has fixed instructions and a response schema, the configured model, and:

- One screen/profile's full before and after PNGs inline. The pictures can show other
  changes on that screen. They are PR-controlled seeded renders, not trusted input.
- Up to 16 code-explained differences for that capture (ID, element, property, before
  and after values; image hashes for a picture-only change).
- The changed web `.css`, `.ts` or `.tsx` paths named by those source hints and their
  patches against the tested first parent, up to 12 KiB combined as JSON. Missing,
  unsupported or oversized patches skip that group instead of sending a partial diff.
- The PR description and linked issue title/body, each limited to the first 4 KiB
  including an ellipsis if clipped. No comments, other files, full artifact, logs,
  environment or GitHub/RWX credentials. Keep private information out of PRs and fixtures.

The [judge](../../tools/ci/visual_review/judge.py) budgets **four attempts and 4 MiB
of raw PNGs per workflow run**, including retries. Each capture gets one request with
at most one retry on timeout, connection failure, HTTP 429 or a server error. Each
attempt has a 20-second timeout, a 2,048-token output limit and a 64 KiB response
limit. Excess items, refusal, invalid IDs or advice, malformed output and outages leave
the affected items **not reviewed by a model**. Summaries are labelled, limited to 70
characters and displayed as untrusted text. Never interpret model output as commands.

### Package checks

From the repository root, use Docker Compose 2.24.4 or later, Helm with Kubernetes 1.33 support, Mike Farah's `yq` v4 and OpenSSL. These [alpha deployments](../../deploy/alpha/deployment.md) are separate from the Testcontainers databases used by `cargo test`.

- `python3 -m tools.packaging.filament` and `python3 -m tools.packaging.workshop` validate Compose, lint and render the charts, check profile combinations, private ports, mounts, origin and Secret references, and reject incompatible settings. The workshop check also verifies that the migration gates are independent of app readiness and preserve the proxy's health check. Neither command contacts a cluster.
- `python3 -m tools.packaging.health_telemetry` runs the pinned collector against synthetic HTTP failures and a private HTTPS OTLP receiver. No real collector is needed.
- `python3 -m tools.packaging.recovery` builds local images. With current builds already available, use `python3 -m tools.packaging.recovery --images PRINTER_IMAGE FILAMENT_IMAGE PROJECTS_IMAGE`. It exercises SQLite-first installation and recreation, both omission profiles, standalone Filament, all-owner PostgreSQL and a mixed Workshop in separate disposable Compose projects. It checks the owners' tables and SQLx histories, retained keys and managed Library, invalid opt-ins, and the existing PostgreSQL-only fixture and Filament-only restore. It does not replay earlier migrations or implement coordinated snapshots.

The recovery check runs `workshop-schema` without application services before
starting the Workshop. The job owns no server or printer session and prepares
only the installed Workshop owners. Projects and Storage migrate independently
when installed. The check publishes no host ports.

Only with permission to create a disposable cluster, run the following **local Docker** test. It requires `kind` with Kubernetes 1.33 or later, `kubectl` and Docker with `save --platform`. Use non-`latest` local tags. The script creates a fresh single-node cluster with its own kubeconfig, never uses a current cluster, and removes the test cluster on exit. It installs both products in separate namespaces and restores Filament into a new Postgres instance with a fresh claim while retaining the other owners' databases. It checks database readiness with and without application ownership and exercises Host and Filament ingress while Projects is unavailable and after it recovers. It does not install a TLS controller or contact phones, printers or Home Assistant.

```sh
docker compose --env-file /dev/null -p alpha -f compose.yaml build prism3d projects
FILAMENT_STANDALONE_SESSION_KEY=unused-for-build \
  docker compose --env-file /dev/null -p alpha -f compose.filament.yaml build filament
docker tag alpha-prism3d prism3d:alpha
docker tag alpha-filament filament:alpha
docker tag alpha-projects projects:alpha
docker pull caddy:2-alpine
docker pull postgres:17-alpine
python3 -m tools.packaging.helm_sandbox --create-kind prism3d:alpha filament:alpha projects:alpha
```

A test must not talk to a live workshop.

Before relying on Projects' 3MF part storage, [check round-trips with real MakerWorld and Printables files](3mf-round-trip.md).

## Plate checks

Run `cargo test --locked -p prism3d --lib --test camera --test sign_in -- plate_check printer_photo_pages` for simulated JPEGs, reference storage, camera changes during capture, access checks and isolation from human clearance. From the root, run `bun run test:elements apps/printers/web/src/elements/plate-check` for the screen. The [local Printers owner sandbox](#temporary-local-only-e2e) runs `e2e/printers-plate-check.owner.browser.ts` for keyboard and pointer calibration, saving, comparison and deletion. Its moving test pattern exercises the actual relay, not real-world detection accuracy.

For automatic checks, run `cargo test --locked -p prism3d --lib --test camera --test production --test bambu -- plate_check pre_print a_late_preparation` on Linux or macOS. The tests use a loopback JPEG server, a simulated Bambu MQTT printer and a staged U1 transfer. The plate-check browser scenarios cover the Admin opt-in, reset after removing the last reference and preparation warnings at desktop and phone widths.

## Timelapse checks

With FFmpeg and FFprobe on `PATH`, run `cargo test --locked -p prism3d --lib --test camera timelapse` for loopback FTPS listing and download, layer capture against a fake Moonraker printer, container inspection, retiming, audio, range requests, admin access and render cancellation. The installed-codec cases use generated video and sound; a run without those tools is not evidence of real encoding. `bun run test:elements apps/printers/web/src/elements/timelapses` from the root covers the user controls.

The Printers service lane and the main coverage job install FFmpeg and FFprobe before running Rust tests. Include both tools when measuring coverage locally for the timelapse worker or native imports.

Run `printers-timelapses.owner.browser.ts` in the [Printers owner sandbox](#browser-sandboxes) for a four-layer mock print, real FFmpeg, the rotated MP4, a byte range and an edited copy. The isolated `e2e/apps/printers/timelapses.browser.ts` scenarios cover desktop and phone settings and explicit review of ambiguous files. No physical printer, USB device or private account is required.

## Streaming overlay checks

`cargo test --locked -p prism3d --test camera overlay_` exercises grant scope, expiry, revocation, stale previews, source replacement, recovery and active socket cutoff. The Moonraker WebRTC tests also join the existing peer from an overlay link. `e2e/streaming-overlays.spec.ts` checks desktop and phone settings and a transparent portrait output. The USB test-pattern scenario below additionally creates a real link, opens it in a signed-out Chromium context, checks the rotated picture and revokes the link during playback. This tests the browser source, not OBS Studio itself.

## USB camera check

`cargo test --locked -p prism3d --test camera usb::` uses a simulated device, not the host's cameras. The isolated Printers browser suite exercises the picker, disconnection and missing-device states. To exercise actual capture and playback with **no USB device**, run this from the repository root:

```sh
python3 -m tools.e2e.sandbox usb usb-camera.spec.ts
```

The extra scenario sets **Maximum frame rate** to 2 fps, reloads and tests the pattern before saving a mock printer. It verifies a persisted quarter turn and measures the arrival times of four WebSocket messages. A separate check compares successive snapshot responses to confirm the picture changes. The scenario disables the camera and restores **Original**. `cargo test --locked -p prism3d --test camera frame_rate::` also exercises simultaneous limited and full-rate viewers with fakes.

This does not validate camera firmware, the Linux UVC driver or permissions. For a physical acceptance check use an authorized Linux test host and the [USB overlay](../../deploy/alpha/discover.md#usb-cameras-on-the-prism3d-host). Verify that the intended view opens, a second viewer shares it, capture stops when both leave, disconnect does not switch to another feed, and reconnect plus retry restores it.

## Temporary local-only E2E

The selected [composed Workshop checks](../../e2e/composed.md) run in hosted CI on SQLite and PostgreSQL, alongside the selected [owner jobs](#browser-sandboxes). The mixed composed run, full bundled suite, standalone login and release scenarios, Supervisor ingress and package persistence checks are local. The isolated `app-browser` matrix does not build or start packages.

Run the suites affected by your PR against the exact candidate commit. From the repository root, use a disposable checkout with no workshop configuration or credentials. The sandboxes [find free ports themselves](#browser-sandboxes); only ingress needs 18081. Use Docker Compose, Bun and the [package check prerequisites](#package-checks). For standalone, ingress or bare-host runs, install the browser dependencies first; use `bunx playwright install --with-deps chromium` on Linux if system browser dependencies are missing.

```sh
(cd e2e && bun install --frozen-lockfile && bunx playwright install chromium)
```

| Affected surface | Command from the repository root |
| --- | --- |
| Real cross-app Workshop composition | `python3 -m tools.e2e.sandbox composed` and `python3 -m tools.e2e.sandbox composed-postgres` |
| Bundled workshop browser behavior | `sh e2e/run.sh` |
| Focused SQLite checks for the two reduced profiles included in each composed run | `python3 -m tools.e2e.sandbox without-projects` and `python3 -m tools.e2e.sandbox without-workflow` |
| Standalone Filament browser behavior | `sh e2e/run-standalone.sh` |
| Home Assistant App ingress | `sh e2e/run-ingress.sh` |
| Fresh package install, restart or restore | `python3 -m tools.packaging.recovery` |
| Filament bare host (also in `app-browser`) | `bun install --frozen-lockfile && bun run build:bare && (cd e2e && bunx playwright test -c bare-host.filament.config.ts)` |

Run the isolated suites separately. Install frozen dependencies from the root and install Chromium as above:

```sh
bun install --frozen-lockfile
bun install --cwd e2e --frozen-lockfile

bun run --cwd apps/filament/web build
(cd e2e && PRISM3D_BROWSER_APP=filament bunx playwright test -c apps.config.ts)
(cd e2e && bunx playwright test -c contracts.config.ts --project='filament-*')

bun run --cwd apps/printers/web build
(cd e2e && PRISM3D_BROWSER_APP=printers bunx playwright test -c apps.config.ts)
(cd e2e && bunx playwright test -c contracts.config.ts --project='printers-*')

bun run --cwd apps/projects/web build
(cd e2e && PRISM3D_BROWSER_APP=projects bunx playwright test -c apps.config.ts)
(cd e2e && bunx playwright test -c contracts.config.ts --project='projects-*')

bun run --cwd apps/settings/web build
(cd e2e && PRISM3D_BROWSER_APP=settings bunx playwright test -c apps.config.ts)
(cd e2e && bunx playwright test -c contracts.config.ts --project='*-settings-stand-in')

bun run --cwd apps/help/web build
(cd e2e && PRISM3D_BROWSER_APP=help bunx playwright test -c apps.config.ts)

bun run --cwd apps/production/web build
PRISM3D_BARE_APP=production bun run --filter @prism3d/host build
(cd e2e && PRISM3D_BROWSER_APP=production bunx playwright test -c apps.config.ts)
```

The conformance runs above use the same browser assertions for owner builds and stand-ins. To also use actual
owner HTTP responses and native event streams in a fresh packaged sandbox:

```sh
bun install --frozen-lockfile
PRISM3D_CONTRACT_USE_SANDBOX=1 sh e2e/run.sh --config contracts.config.ts \
  --project=filament-owner --project=printers-owner
```

Use freshly built images from the candidate, not previously published images. In the PR, record the tested commit SHA, exact commands and results (including failures or skips); link or attach relevant Playwright reports, traces or recovery logs where available. State which suites were not run and why. A green `RWX: Prism3D` check is not evidence that any of the wider local suites ran.

Hosted Workshop jobs run in parallel and require both engines to finish the same scenarios.
Each job verifies the full six-store Workshop, including spool and Discover settings after
application restarts. It runs the same reduced-release checks without Projects (three stores)
and without the workflow (five stores) in separate projects using the matched image builds.
RWX checks both completion values against the selection checkout. A mixed-engine package is not
a substitute for either lane. Owner suites keep their own disposable databases.

## E2E build cache

[RWX image builds](#rwx-image-builds) use BuildKit caches for the selected services, not a GitHub Actions cache. The Dockerfile's `rust-cache` target lets you check all four builds locally: the three services and the disposable Projects identity Host.

To check reuse locally, run `docker buildx build --target rust-cache --output type=cacheonly --progress plain .` before and after an edit. Look for `CACHED` on the corresponding `RUN cargo build` steps. The printer and filament builds both select the same two packages to preserve Cargo feature resolution, but each builds only its own `--bin`.

| Changed input | Rust release builds that should run |
| --- | --- |
| `project-service` source, build script or migrations | Projects only |
| `prism3d` source, build script or migrations; `apps/printers/service` source | Printer only; Machines PostgreSQL migrations also feed the Projects Host fixture via `test-support` |
| `filament-service` source, build script or migrations | Workshop and standalone Filament |
| `storage/service` source | All four, including the Projects identity fixture through Host's development dependencies |
| `host/service`, `shared/http`, `shared/home-assistant`, `prism3d-identity`, `prism3d-ai`, `prism3d-home-assistant` or `filament` library source or fonts | Printer and Filament services and the Projects identity fixture |
| `crates/contracts` or `shared/snapshots` source | All four |
| `test-support` source | Projects identity fixture only |
| Web assets, `crates/*/tests/` or filament API documents | None |
| Workspace or crate manifests, `Cargo.lock` or `rust-toolchain.toml` | All four, including the shared dependency layer |

These boundaries apply to the sandbox images, not test selection. If a service gains a local dependency, include that crate in the service's Dockerfile `COPY` inputs.

CI loads the exact candidate's images locally, then hands them to the same isolated sandbox runner used for local reproduction. The test runner tears down its own project on failure as well as success. The job exports no image to a registry and changes no deployment settings.

To compare CI timings, record the image build, combined sandbox and browser setup, Playwright and teardown steps separately. Compare the same revision with cold and warm caches separately, including cache transfer time and failed attempts.

### RWX image builds

When a real sandbox is selected, [RWX](../../tools/e2e/rwx_images.py) prepares local BuildKit caches
from the same Dockerfiles as Compose. `image-rust-source` builds dependencies from the workspace
manifests and lockfile. Each selected binary imports that cache independently. The Filament pair
shares `image-filament-rust`; Projects shares `image-project-rust` and `image-projects-fixture-rust`,
without building the Workshop binary. `image-web` and, when needed, `image-mocks` start independently. These
tasks depend on the resolved Rust or Bun base image digest, not the PR SHA, browser fixtures or
unit test results. Keep their input filters aligned with Dockerfile `COPY` instructions.
The Printers jobs omit `image-project-rust` and share one `printers-web` output for the
Printers-only mount. Neither job waits for Projects, even when the composed suite also runs.

`image-cli` supplies checksum-verified Compose and Buildx plugins for the final assembly because the
runner's stock Compose lacks `build --print`. Each engine runs Compose `build --print`
and Bake on the full checkout via the [hosted sandbox runner](../../tools/e2e/hosted.py).
BuildKit checks the current inputs and can
rebuild on a miss, including when the Dockerfile starts using a file absent from a filter. The
resulting tags belong to that task. The sandbox uses those images with `--no-build`,
starts fresh databases and runs Playwright again. No Docker daemon, workshop volumes, credentials
or Playwright results are restored.

For a scenario-only edit, check `CacheHitFromTaskID` for the selected image producers and `CACHED` on
the Rust and web builds in the fresh Bake log. A Projects service edit should rerun its binary
producer, not the Workshop binary or web build. Changing a workspace manifest invalidates the
shared Rust build and all selected binary producers. Compare elapsed time including cache transfers.

## Rust owner checks

[`rust_owners.py`](../../tools/ci/rust_owners.py) assigns Cargo packages to owner lanes and verifies the
actual Cargo test executable inventory before running it. New tests in a package stay with that owner;
an unassigned package fails planning instead of disappearing. The lint job checks the same selected
packages and their production budgets. It runs in parallel so a service's tests do not wait for lint.

| Owner | Packages |
| --- | --- |
| Printers | `printer-service`; owner tests run with SQLite and PostgreSQL |
| Combined Prism3D | `prism3d` integration harness and binary, with Machines on SQLite and PostgreSQL |
| Filament | `filament-service`, `filament`; the same owner tests run with SQLite and PostgreSQL |
| Projects | `project-service`; the same owner tests run with SQLite and PostgreSQL |
| Production | `production-service`; the same owner tests run with SQLite and PostgreSQL |
| Host | `prism3d-host`, `prism3d-host-db`, identity, AI and Home Assistant; the same owner tests run with SQLite and PostgreSQL |
| Storage | `prism3d-storage` with the registry feature, including both database engines |
| Shared | Contracts, common HTTP and Home Assistant protocol, snapshots, Observations, test support and benchmark targets |

Only the LLVM mappings and execution profiles travel to the coverage task, which combines the
selected lanes' counters before exporting LCOV. [RWX](../../tools/ci/rwx_owners.py) runs all
owners on Main with the same package scopes, features, engine selectors and pinned toolchain as
the PR lanes. This is owner coverage, not an additional `cargo test --workspace` pass with
workspace-wide feature unification. The `shared` lane exercises the local Testcontainers fallback.

For a direct Filament run, set `FILAMENT_TEST_ENGINE=sqlite` or `FILAMENT_TEST_ENGINE=postgres`
and run `cargo test --locked -p filament-service`. The SQLite pass creates fresh owner files and
still provisions disposable PostgreSQL databases when a test uses the Host sign-in or Machines
contracts. Verifying the read-only catalog does not exercise the Filament owner database.

For Machines, set `MACHINES_TEST_ENGINE=sqlite` or `MACHINES_TEST_ENGINE=postgres` and run
`cargo test --locked -p printer-service -p prism3d`. The SQLite fixture creates a fresh owner file
per test. Host, Filament and PostgreSQL-only peer fixtures use their existing disposable databases.

For Host, set `HOST_TEST_ENGINE=sqlite` or `HOST_TEST_ENGINE=postgres` and run
`cargo test --locked -p prism3d-host -p prism3d-host-db -p prism3d-identity -p prism3d-ai -p prism3d-home-assistant`.
Host fixtures assert the selected native database. A Filament run does not override Host's
database selector or the PostgreSQL-only peer fixtures it explicitly needs.

For a direct Projects run, set `PROJECTS_TEST_ENGINE=sqlite` or `PROJECTS_TEST_ENGINE=postgres`
and run `cargo test --locked -p project-service`. The Projects executable uses a separate
managed Storage catalog regardless of its owner engine. `e2e/run-projects-standalone.sh`
uses local SQLite for Projects but the existing PostgreSQL-backed Host fixture for sign-in.
Use `python3 -m tools.e2e.sandbox composed` for an all-SQLite Workshop and
`python3 -m tools.e2e.sandbox composed-postgres` for separate PostgreSQL owner databases.

For a direct Production run, set `PRODUCTION_TEST_ENGINE=sqlite` or
`PRODUCTION_TEST_ENGINE=postgres` and run `cargo test --locked -p production-service`.
The Workshop's `production_queue` suite reads both native databases through the
same HTTP adapter and disposable Host. The packaged Workshop uses the Production
SQLite file only when the workflow is selected, unless the owner opts into PostgreSQL.

`cargo test --locked -p filament-service --test application sqlite_release::` starts the
standalone binary with no PostgreSQL service or URL, signs in, and checks the same inventory
and Host session after a process restart. `cargo test --locked -p prism3d --test filament_release`
also checks the mixed-engine Workshop alongside the PostgreSQL comparison. Neither replaces
the [package persistence check](#package-checks).

For normal development use `cargo test`. To reproduce a PR owner lane with `llvm-tools-preview` and the
[CI version of cargo-llvm-cov](../../.rwx/benchmark.yml):

```sh
(
  set -eu
  export CARGO_PROFILE_TEST_DEBUG=line-tables-only CARGO_INCREMENTAL=0
  inputs=$(mktemp -d)
  trap 'rm -rf "$inputs"' EXIT
  python3 -m tools.ci.rust_owners lint storage
  python3 -m tools.ci.ratchet clippy --owner storage
  python3 -m tools.ci.rust_owners test storage "$inputs"
  python3 -m tools.ci.rust_owners report "$inputs" storage
)
```

### Disposable PostgreSQL for Rust tests

`rust_owners run` and `test` use [one server](../../tools/ci/rust_postgres.py) per owner or
peer job, across binaries and both engine passes. SQLite passes still need PostgreSQL for
explicit peers; they do not change the engine used for the owner's own files. Lint, map
merging and publication need no server.
The `shared` lane is the plain Cargo control. Snapshot and Observations tests
exercise both engines with the local Testcontainers fallback. The fixture test
also lends its server to its subprocesses.

The disposable job server allows 256 connections. At 18 test threads the Filament → Machines
peer lane reached 137 simultaneous clients across owner pools, background workers and listeners.
PostgreSQL's default 100 slots caused connection refusals. The higher limit leaves room for
fixture setup and restarts without changing pool sizes, timeouts, test concurrency or local
Testcontainers defaults.

Run from the repository root with a local Docker engine:

```sh
cargo test --locked -p test-support --test postgres
python3 -B -m tools.ci.rust_postgres cargo test --locked -p test-support --test postgres
python3 -B -m tools.ci.rust_owners run filament-machines
PRISM3D_TEST_DOCKER=1 python3 -B -m unittest tools.ci.tests.rust_fixtures_test
```

Use `rust_owners test filament-machines "$inputs"` with a fresh directory for the instrumented
peer lane. Count the server startup lines and compare Cargo's per-binary results and elapsed
times for both engines. The last command exercises overlapping jobs, failed setup, failing
children and cancellation on Docker; ordinary tooling tests use a stand-in.

Never set `PRISM3D_TEST_POSTGRES` yourself. The wrapper rejects an inherited setting, strips
database URLs and libpq overrides, and passes a random loopback port and one-time password
only to the test command. Both sides derive one private directory under the temporary root
from the job identity and port. The fixture rejects links and checks the directory and the
server identity before issuing database DDL. A stale or invalid setting fails instead of selecting
a different server. Without the wrapper, Cargo uses the existing process-local Testcontainers
lifetime. Neither mode uses the Compose stack.

The job directory holds no credentials or database contents. A dropped fixture leaves an empty
marker. The next fixture can claim one marker, even from another process, to drop that database
before creating a fresh one. A listener or pool may still be disconnecting: skip busy markers
and put one back if a connection races the drop. No live sessions are forcibly terminated. This bounds accumulation
on long runs without cloning migrated data. On success, failure, interrupt, hangup or termination
the wrapper removes only its labeled container and anonymous volume, including any unclaimed
databases. A hard kill or lost Docker daemon can prevent teardown.

### Disposable RustFS for Rust tests

The same [job lifetime and cancellation handling](../../tools/ci/rust_fixtures.py) owns one
[pinned RustFS](../../crates/test-support/rustfs-image.txt) for Storage, Projects or the
`projects-production` peer, including both Projects engine passes. The `shared` lane
exercises Testcontainers instead. Lint and report generation start neither
service. Storage registry tests still need both databases; the S3 transport alone needs no database.

The wrapper publishes only a random loopback port and waits up to 45 seconds for HTTP 200
from `/health/ready`. Never set `PRISM3D_TEST_RUSTFS` or its cleanup label yourself. Cargo
receives a container ID and random label, not a storage URL or keys. Once per process,
[`RustfsServer`](../../crates/test-support/src/rustfs.rs) checks Docker's running container,
identity, image and port mapping and reads its generated test keys. A stale or incomplete
setting fails the test. Plain Cargo instead starts a Testcontainer on demand; only overlapping
fixtures in that process share it, and the last one dropping releases it.

Storage's transport and `writes` targets and Projects' Library and release tests each create
fresh UUID-named buckets and runtime-local clients. The generated credentials can access
all buckets on this disposable server: names isolate data, **not permissions**. Keep policies,
relays and mutations private to the fixture. None of these tests needs a server reset; the
release restart is a service restart. Remaining buckets leave with the owner's container and
anonymous volume, never through a server-wide sweep.

Run from the repository root with Docker:

```sh
cargo test --locked -p test-support --test rustfs
cargo test --locked -p prism3d-storage --test writes s3::processes::
python3 -B -m tools.ci.rust_fixtures cargo test --locked -p prism3d-storage --lib s3::tests::
python3 -B -m tools.ci.rust_fixtures cargo test --locked -p prism3d-storage --test writes s3::processes::
RUST_TEST_THREADS=4 python3 -B -m tools.ci.rust_owners run storage
RUST_TEST_THREADS=4 python3 -B -m tools.ci.rust_owners run projects
RUST_TEST_THREADS=4 python3 -B -m tools.ci.rust_owners run projects-production
```

Count the RustFS startup lines and distinct container IDs per job, not per engine. To compare
with unwrapped runs, observe Docker events on an otherwise idle engine in another terminal:

```sh
docker events --filter type=container --filter event=start --filter event=destroy \
  --filter "image=$(cat crates/test-support/rustfs-image.txt)" --format '{{.Action}} {{.Actor.ID}}'
```

On `7a0800865` with four test threads, the local owner commands started three RustFS containers
for Storage and seven for Projects (five on PostgreSQL and two on SQLite). Unwrapped counts
depend on fixture overlap. Compare with the [hosted peer baseline](https://github.com/prism3d-app/prism3d/issues/783#issuecomment-8051982394)
by scope: that experiment ran Library alone, not the full Projects owner.

## Coverage

### Required on RWX

The uncached [coverage-gate](../../tools/ci/coverage/rwx.py) uses the verified two-parent
checkout and this run's `owner-reports` artifacts from `coverage` (tested merge) and
`main-coverage` (first parent). It applies the ignore rules and targets in `codecov.yml`.
A missing selected report, a changed production file without coverage, invalid counts,
or a threshold failure fails the RWX run.

- Patch: at least 95% of measured lines added or changed in production files against the merge's
  first parent. Compare renamed files to their original blobs. No changed executable lines means
  no patch denominator, not an exemption from project or file checks.
- Project: at least 95% across selected owners plus **only** omitted owners' exact Main file totals.
  Fresh measurements replace a selected owner as a unit. No PR verdict is carried over.
- [Whole-file floors](#whole-file-coverage): check every changed production file, including renames.
  If a previous measurement is needed, use only the exact tested base.

On a push, `main-source` checks out the pushed SHA. On a coverage PR, the same jobs run in
parallel with the selected PR owners, starting from the merge's first parent in a separate
workspace. RWX reuses successful `main-rust-*` and `main-web-*` tasks by their filtered source,
commands, tools and dependencies. A cold cache rebuilds those measurements on RWX. No lookup
of a previous run, upload credential or Actions/Codecov wait is needed. Baseline tests don't
report duplicate Captain results. Docs-only PRs run neither coverage graph.

`main-coverage` packs all owners afresh, with the checked-out commit and SHA-256 checksums.
For carryforward or a relative floor the gate checks that SHA, every owner and every checksum
before reading the measurements. These checks detect inconsistent artifacts, not malicious PR
code. If a baseline isn't ready, inspect the `main-*` jobs in the **same RWX run**. Retry failed
producers or assembly on the same tree. Never substitute the latest available report. An Actions
upload failure affects Main publication, not the merge decision.

### Advisory PR comments on Codecov

[Publish PR coverage](../../.github/workflows/pr-coverage.yml) reuses RWX's measured LCOV; it
does not run tests or decide whether a PR can merge. The credential-free `Visual review request`
signals a workflow on `main` for same-repository and fork PRs. The collector uses the existing
`main-coverage` environment's read-only RWX credential, waits for the linked PR run, and
requires a successful run with fresh `coverage` and `coverage-gate` tasks. A run with no
selected coverage needs no report. A pending, cancelled or unverifiable run never falls back
to an older one.

The collector matches the tested merge and both parents against GitHub, then passes only
validated owner LCOV to a separate GitHub OIDC job. That job checks out only trusted workflow
code. It indexes the tested Git tree for Codecov's file list without checking out PR files.
It uploads one report per selected owner to the **tested merge SHA**, with the PR number and
exact first parent. This preserves line numbers when the head and merge trees differ. For
partial uploads, the collector waits for complete coverage on that exact first parent so that
unselected flags can carry forward.

The publisher rechecks the open PR's merge before uploading and again before requesting
evaluation after all selected reports are processed. Codecov posts the advisory comment
according to `codecov.yml`; unchanged coverage can suppress it. RWX remains the required
coverage gate, and PR coverage is not sent to Repowise.

If an upload fails for the current merge, retry the failed job while the LCOV artifact is
available. If the artifact expired or RWX was rerun, use **Run workflow** on `main` with the PR
number. If GitHub generated a different test merge, rerun RWX first. After enabling this
workflow on `main`, confirm that Codecov comments on a PR with changed measured coverage and
that `RWX: Prism3D` remains the required check.

### Main publication on Actions

RWX is the only producer of Main coverage. The push runs each Rust and web owner separately,
including the release harness, and assembles all flags in `main-coverage/owner-reports`.
[Publish Main coverage](../../.github/workflows/main-coverage.yml) uses GitHub OIDC for
[Codecov](https://app.codecov.io/gh/prism3d-app/prism3d) and [Repowise](https://repowise.dev/repo/prism3d-app/prism3d).
It does not build the application or run tests. A Repowise upload failure warns without failing CI.

For the required PR verdict, inspect `coverage-gate` and the `coverage` task's `owner-reports`
artifact in RWX. A Main upload is not a measured PR result, and neither is a Repowise estimate.

**Setup:** restrict the `main-coverage` GitHub environment to workflows running on branch `main`
(no tags or PR refs).
Store `RWX_ACCESS_TOKEN` there as an environment secret, not a repository secret. Use an
[RWX service account](https://www.rwx.com/docs/service-accounts) with only `run:read`, no
inherited write grants. Rotate the token before expiry. Only the download step uses it;
the download job cannot request an OIDC token and the upload job cannot read that environment.

**Verify RWX Main coverage** [waits for the exact pushed SHA](../../tools/ci/coverage/from_rwx.py)
in `.rwx/benchmark.yml`. It requires a successful GitHub push run on `main`, not a PR's first-parent
baseline, CLI run or targeted task. It checks the commit, checksums and complete owner set before
retaining just the LCOV files for 30 days. No fallback to an older commit or duplicate test run.
If verification fails, check environment access and the linked RWX push. Recover the failed
producer on that SHA first, then retry the failed Actions jobs.

**Publish coverage** downloads and revalidates those reports for the exact push SHA and workflow run.
After an upload or evaluation request fails, rerun the failed coverage job, not all jobs. Main reuses
its packed reports. A publication rerun sends a fresh set of
Codecov uploads for the new attempt. Missing or expired artifacts cannot be replaced by another run.
After publication, **Verify Main file report** waits up to three minutes for the exact push's
completed Codecov report and file totals. A failed-job retry here repeats only the read, not uploads.

The [publisher](../../.github/actions/publish-coverage/action.yml) waits for Codecov to process
every owner flag for this push, run and attempt before requesting evaluation. `manual_trigger`
keeps Codecov from judging an incomplete upload.

To measure after landing, time from the Main push run's `created_at` to `Verified Codecov uploads`
for all flags on that SHA and attempt, then to `Verified Codecov Main file report`. The latter includes
startup of the read-only runner, an upper bound on availability, not a server-side timestamp.
Record queue, dependency restores, Rust jobs (including disk use after map export), web, artifact
transfer, merger and publisher separately. Compare a real narrow PR's tested parents and selection
with the resulting coverage log. A topic branch cannot publish a Main baseline.

Flag paths are disjoint and follow source ownership, not where a test ran. The combined `prism3d` Rust
harness has no new flag: its source remains in `host-service`, which always requires the bundle's maps.
Peer lanes have no new flags either. One owner can exercise a
second owner's code: the Rust merge and Bun report assembly keep those measured hits for flags selected
in the same run. A flag that was not selected is carried forward, never overwritten by incidental hits.
`bun test --coverage` reports only imported files, so assembly counts unimported production sources at
zero for selected web flags. Integration tests count toward Rust coverage; Playwright does not count
toward either language. Repowise still receives one aggregate LCOV per measured language.

For local patch coverage, use the flags and exclusions in [`codecov.yml`](../../codecov.yml) to identify eligible lines added or changed by the PR. Run the relevant tests with LCOV and compare the changed lines against the reports. At least 95% must be covered. If the selection misses changed code, expand it; a missing report or untested file is not an exemption. A passing test count or Playwright run is not coverage evidence.

If there are no eligible changed lines, record **patch coverage: not applicable** with the reason. A rename can still require [whole-file coverage](#whole-file-coverage). If neither check applies, do not generate application coverage solely for that determination.

To collect full local reports when needed:

```sh
cargo llvm-cov --workspace --lcov --output-path lcov.info
bun run test:release --coverage --coverage-reporter=lcov --coverage-dir=coverage/release
bun run test:elements --coverage --coverage-reporter=lcov --coverage-dir=coverage/elements
python3 -m tools.ci.coverage.web_lcov coverage/release/lcov.info coverage/elements/lcov.info
```

Do not lower the thresholds in `codecov.yml` to land a change. Add the test.

### Whole-file coverage

RWX evaluates each changed production file separately. A well-tested file cannot compensate for a poorly tested one. The 95% project and patch checks still apply.

| File on the PR base | Minimum on the PR head |
| --- | --- |
| New file or no previous measurement | 95% |
| Below 90% | 90% |
| From 90% to below 95% | Keep at least its previous coverage |
| At least 95% | 95% |

[The file check](../../tools/ci/coverage/file_floors.py) uses the tested merge's first parent for both the diff and the LCOV baseline. Git-detected renames use the old production path for the baseline. Deleted and untouched files do not block the PR. [#574](https://github.com/prism3d-app/prism3d/issues/574) tracks existing files below 90%.

The check covers Rust sources under `crates/*/src`, `host/service/src`, `storage/service/src` and `apps/*/service/src`, and TypeScript and TSX under the web source roots above. It respects `codecov.yml` exclusions and skips test modules and helpers, TypeScript declarations and web entry points exercised by Playwright. Missing head coverage for an eligible file fails the check.

For local preflight, compare the whole file's covered and executable lines in LCOV, not just the edited lines. At 95% or higher no baseline is needed. Otherwise, for a modified file, compare with the exact base's `main-coverage` artifact (`reports/<owner>.lcov`). Compare exact ratios, not rounded percentages.

## Runtime evidence

[Repowise runtime evidence](../../.github/workflows/repowise-evidence.yml) runs on pushes to `main` and manually. The default `benchmark` measurement uses Hyperfine to time the release build of `filament-service check-catalog` after three warmups, with 20 measured runs. It reports end-to-end wall time, including process startup, without relying on `perf` to resolve source locations. It does not rank individual functions.

To collect function-level CPU evidence instead, choose `collapsed` or `speedscope`. Each mode profiles ten runs and requires resolved Filament source locations. Speedscope re-encodes the same folded stacks, preserving sample weights and source positions. All modes use the same pinned catalog and command as the image build to measure opening and validating the catalog, not serving HTTP requests or running the test suite. No database or workshop connection is needed.

The workflow saves the measurement as a GitHub Actions artifact before sending it to Repowise in its explicit format using GitHub OIDC. The standalone evidence workflow fails unless Repowise returns HTTP 202 with `"status":"accepted"`; it does not affect the repository's required test checks. A refused upload logs the HTTP status and response, including a request ID when provided. For an upstream 502 or 503, rerun on `main` after service recovers. If it persists, send Repowise support the run URL, status, request ID if available, and measurement format. Accepted runs appear under **Code Health → Performance** in [Prism3D on Repowise](https://repowise.dev/repo/prism3d-app/prism3d).

### SQLite interaction benchmarks

[SQLite interaction benchmarks](../../.github/workflows/interaction-evidence.yml) runs nightly at 05:23 UTC and manually on `main`. Each job uses a fresh [browser sandbox](#browser-sandboxes), not a live workshop. The three app jobs use the real owner releases. The fourth runs the packaged Workshop. Only the performance runs are SQLite-only; backend correctness checks are unchanged.

| Sandbox | Start | Visible result in Chromium |
| --- | --- | --- |
| Printers | Click Pause on a simulated printing U1 | The fleet card offers Resume. The fixture must also report paused before the test resumes it. |
| Filament | Submit one stock import in a second tab | My Spools shows the new link without a reload. |
| Projects | Click Save project for the same fixture 3MF with a new title | The Library detail shows the saved title. The test also checks the save response and revision. |
| Workshop | Submit a weight change from a second tab | The Printers slot shows the new Filament weight without a reload. |

After three warmups each job keeps 20 rounds. Browser timestamps measure to the frame after the result has had a paint opportunity. The raw `benchmark-samples.json` also records when the result first appeared in layout and, for two-tab updates, when the writer received response headers. These are elapsed times from the same start, not additive stages. Sign-in, fixture setup and Playwright assertion retries are not timed. Compare a series with itself across runs, not against another scenario or a different machine. These timings are not CPU profiles or distributed traces.

Each `interaction-<app>` artifact includes the raw samples and the Repowise summary. Only a complete set of four distinct series is uploaded, as one `Prism3D SQLite interactions` workload. To reproduce locally, run from the root (use different `--output` paths to keep results from multiple runs):

```sh
bun install --frozen-lockfile
python3 -m tools.e2e.hosted printers-web
export PRISM3D_E2E_PRINTERS_DIST="$PWD/host/web/dist-release/printers-only"
python3 -m tools.e2e.sandbox printers --engine sqlite --config interaction.config.ts --output test-results/printers-interactions
sh e2e/run-standalone.sh --engine sqlite --config interaction.config.ts --output test-results/filament-interactions
sh e2e/run-projects-standalone.sh --engine sqlite --config interaction.config.ts --output test-results/projects-interactions
python3 -m tools.e2e.sandbox composed --config interaction.config.ts --output test-results/workshop-interactions
```

### My Spools browser search

Run [My Spools browser benchmark](../../.github/workflows/web-benchmark.yml) manually on `main` to measure search in Chromium against the built app. The disposable workshop uses a separate port (`18080`) and seeds 400 spools through the API. The browser measures from the search input event to a paint opportunity after the 80 matching results are rendered. Sign-in, seeding, the first page load and inventory request, and resetting the search are outside the timer. My Spools filters the loaded inventory locally, so the result is browser interaction latency, not API latency.

The workflow runs three warmups and keeps 20 rounds. Its `my-spools-benchmark` artifact contains the raw samples and the median, mean, minimum, maximum, and standard deviation. It saves the artifact before attempting the Repowise benchmark upload. An upload failure does not discard the result or block merges, and the benchmark is not part of the regular Playwright suite.
