# Testing

This guide is how a test is written and how a reviewer judges one. A passing test is not evidence by itself. The question in review is whether the test would fail if the behavior were wrong.

How to run the suites, what CI checks and the coverage floors are in [CI and tooling](ci.md).

The affected-owner CI runs the [composed Workshop check](../../e2e/composed.md) on SQLite and PostgreSQL for app implementation and cross-owner changes. Run affected [wider local E2E scenarios](ci.md#temporary-local-only-e2e) locally and record the candidate, commands and results in the PR. CI selection changes where E2E runs, not what the suites must prove.

## Which suite proves it

Behavior is proven by a test in the suite that owns the code, in that code's language. The test is committed with the change.

| Code | Proven by |
| --- | --- |
| Rust services and libraries | `cargo test`: unit tests beside the code, integration tests under the crate's `tests/` |
| Web screens and elements | `bun run test:elements` and `bun run test:release` from the repository root; the latter checks release entry and composition |
| Public site | `bun run build:site` then `bun test site/__tests__` for the converter handoff, rendered routes and link checks. Run `(cd e2e && bunx playwright test -c site.config.ts)` for the built site's navigation, appearance and local Pagefind search. |
| Browser behavior owned by one app | The app's Playwright suite in `e2e/apps/` |
| One app's browser behavior that needs real persisted state, device simulations or generated files | The app's standalone `*.owner.browser.ts` suite against its actual API |
| A publication used by another app | The shared owner/stand-in Playwright conformance suite |
| Installed apps, shell navigation, shared admission, and real cross-app handoffs | Bundled Playwright in `e2e/` |
| Build, CI and release tooling | Its own tests under `tools/` ([tooling languages](ci.md#tooling-languages)) |

- Do not write a Python, shell, `curl` or Node script to check product behavior, whether it is committed or thrown away. If a behavior is worth checking, add or run a test in the table above.
- Output from an ad hoc script is not validation. Report the suite command and its result.
- To explore a running service, use the disposable Compose stack. What you learn there becomes a test before it is relied on.

## What a test must prove

- **It names the behavior.** The test name states what the code does for its caller, such as `a spool below its empty weight reads as zero remaining`. It does not name a function or say `works`.
- **It can fail.** Before relying on a test, break the behavior and see the test fail for that reason. A test that still passes with the production change reverted is rejected. Say in the pull request how it was seen to fail.
- **The expected value is known independently.** Write the answer the behavior should give. Do not compute it with the code under test, copy its logic into the test, or assert what a stand-in was told to return.
- **The assertion is specific.** `is_ok()`, `is_some()`, `toBeTruthy()`, `toBeDefined()` or "did not throw" is not enough when the value is known. A failure test asserts which failure.
- **It asserts the outcome.** Check the stored row, the response, the published event or the state a person sees. Do not check how many calls were made or in what order when the outcome can be checked.
- **It has one reason to fail.** A test that walks through five behaviors hides the last four when the first breaks.
- **It is deterministic.** No fixed sleeps, no wall clock, no unseeded randomness and no dependence on test order. Wait for the result, and advance a controlled clock for periodic work.
- **Failure and recovery are tested.** A new behavior covers what happens when its input is refused, its dependency is unavailable and the dependency comes back.
- **Coverage is not the proof.** A line that ran without an assertion depending on it is untested. Do not add a test whose only purpose is to execute lines.
- **Fixtures are invented.** No real names, addresses, access codes, invoices or workshop data.

## Assert on values, not text

A test that searches a string passes for the wrong reasons and fails for harmless ones. Assert on a typed or parsed value.

- Do not assert that a string contains, starts with, ends with or matches a pattern. This covers `contains`, `starts_with`, `matches!` on a string slice pattern, `toContain` on a string, `toMatch` and regular expressions.
- **Errors.** Assert the error's variant and its fields. For an HTTP answer, assert the status and the `code` in the body. Never assert the wording of a message.
- **Structured output.** Parse JSON, SDP, G-code, 3MF XML, HTML and SQL results, then assert on the parsed fields. If production code only offers the text, give it a typed value to produce the text from, and test that.
- **Configuration and source.** Do not assert on the text of a workflow, a Dockerfile, a manifest or a source file. Run it and assert what it does.
- **What a person sees.** Assert the state, not the copy: that an alert is shown, which error it stands for, that a control is disabled. Wording can change without breaking a test. See [web component tests](#web-component-tests).

**Review question: would rewording alone break this test?** That includes exact equality on an error sentence and finding an element by its message just to prove the message appeared. Moving the expected sentence into a constant does not make it a value assertion. Use the error code, the record or control affected, or a visible state such as `data-error="upload_needed_for_print"`.

If the warning or recovery advice is itself important, check which consequence or ordered steps the person is shown, and that the content is visible or exposed as an accessible description. An identifier on an empty warning is not enough. Rewording should leave the test green; removing the warning, showing the wrong consequence or dropping a recovery step should fail it.

A literal is the right expected value when it is the independently known answer. `assert_eq!(remaining_grams, 750)` is correct. Membership of a typed value in a collection is also a value assertion. Fixture values such as a file name or spool code are data, not copy. Finding a control by its accessible name is appropriate when the name identifies the control you use, rather than serving as proof of the outcome.

Production policy numbers have names, units and reasons. Tests can assert an independently known number directly; don't import the production timeout, limit or retry count to calculate the expected result of the policy it controls.

Beyond value assertions, two cases may compare text:

- The exact text is the contract with something outside this code, such as a label payload, a QR payload or a file name a printer requires. Compare the whole string for equality.
- The test proves that a secret or an untrusted input is absent from an output. Say so in the test name.

Replace assertions that search or pin prose when you next change the test. Do not add new ones.

## Trophy

[ADR 0005](../adr/0005-testing-trophy.md) fixes the shape. Tests are wide at the integration layer.

- Unit tests cover a decision that does not touch I/O, such as a weight calculation or a QR payload.
- Integration tests run migrations and queries against a [disposable Postgres](ci.md#disposable-postgresql-for-rust-tests) and S3 operations against [disposable RustFS](ci.md#disposable-rustfs-for-rust-tests). Plain `cargo test` starts Testcontainers; the Rust job wrapper can supply either server instead. A missing Docker daemon fails the run. It is not a skip.
- Printers, Home Assistant, ntfy, Obico, and the identity issuer use recorded fixtures and fakes. They do not get containers.
- Browser scenarios run in the smallest setup that can reject the failure. The isolated app suite opens the real routes in Chromium; the bundled suite opens the Compose sandbox only when the assertion depends on release composition or more than one owner. Mock Service Worker handlers describe the external APIs and are served as an HTTP server the printer service calls. The screen's decisions remain the Bun unit tests. A record or protocol change is not blocked only because a browser scenario does not exist yet.

### Isolated app and bundled browser tests

Start one real app in a bare document with its own routes, production components and runtime. Supply its private
HTTP boundary with deterministic fixtures. If the app consumes another owner's publication, mount a stand-in from
the published contract, not that owner's app. Check the same outcomes against the stand-in and the real published
implementation. When an assertion depends on the real owner's response or event, exercise that boundary against a
disposable owner as well; a fixture cannot attest to the server's behavior.

Use the standalone owner sandbox for browser scenarios whose assertions require production storage or media.
It starts the owner and its platform dependencies, with a verified test profile and no peer app service. Use these
runs to preserve assertions on stored state, exact bytes, actual media or a real owner event. The lightweight hosted
app jobs intentionally do not start these packages. The separate [owner checks](ci.md#browser-sandboxes)
run each selected app's real scenarios with SQLite and PostgreSQL. Verify the owner's persisted data
on the requested backend; checking just the Host, a catalog, or a reachable server is insufficient.

Reject an isolated browser test that replaces the app under test, calls through the release proxy, mounts the
shell or a peer app, uses a live external service, or treats a private API fixture as conformance. Settings can
mount `settings-page` at `/settings` when Settings itself is under test, not as a peer for other apps. Reject a new
bundled scenario that could check the same outcome with one app. The bundled scenario must name the release or
cross-owner behavior that requires it. Verify an installed-app list and navigation in the release, exercise one
shared sign-in, and check each actual cross-app handoff at its two real endpoints. Keep owner errors and recovery
in the owner suite unless they depend on the composition itself.

When moving coverage, map old assertions to their destinations, not just old file names to new files. Keep the
original scenario when an owner suite can't yet enforce its outcome. This includes wrong-owner admission,
server-produced data and restart or replay evidence that a fixture cannot establish. See the
[app browser coverage map](browser-coverage.md) and [local commands](ci.md#temporary-local-only-e2e).

### Running Rust integration tests

Cargo runs test binaries in sequence, but tests inside one binary can run together. In `apps/filament/service/tests/`, add a test module to the relevant group's `main.rs` rather than creating another top-level executable. The groups are `application`, `imports`, `inventory`, `locations`, `printers`, `public_api` and `spoolman`. For example:

```sh
cargo test -p filament-service --test printers
cargo test -p filament-service --test printers printer_moves::
cargo test -p project-service --test library
```

Overlapping fixtures share a disposable Postgres server, including across binaries in a wrapped job.
Each `test_support::postgres()` still gets an empty database and its own pool. Apply the owner's
normal migrations and keep the returned fixture alive through all workers, restarts and reads,
not just until a URL or pool has been cloned. Never stop the shared server. Queries that inspect
or terminate sessions by activity must limit them to the fixture's database.

Storage and Projects fixtures borrow `test_support::RustfsServer::shared()` across binaries in
a wrapped job, or across overlapping local fixtures. Create a fresh bucket and client on each
fixture's Tokio runtime. Use only its bucket, even when listing, changing policy, corrupting or
deleting objects. Keep the server handle alive through relays, service restarts and child processes.
Never reset the server or sweep buckets. Tests needing destructive server control must use a
separate disposable fixture, not this shared one.

The Machines integration fixtures use `MACHINES_TEST_ENGINE=postgres` (the default)
or `MACHINES_TEST_ENGINE=sqlite`. SQLite fixtures each own their migrated temporary
file. `--test` targets that also exercise Host or Filament still use those owners'
independent fixtures; switching Machines to SQLite does not skip or change them.

For periodic work, `filament-service` tests can advance the current test's Tokio clock with `support::advance`. Set up the real connection first, then advance by the expected interval. The helper resumes time before the test waits for a database notification or WebSocket message, so the I/O timeout still bounds a real wait.

## Review

A review of a change looks at the tests before the prose. Reject the change when any of these are true:

- A migration, query, or object-storage call is tested only with a mock, or by inspecting a SQL string.
- An integration test is ignored or skipped because Docker is absent.
- A printer, Home Assistant, ntfy, Obico, or sign-in test starts a container for that protocol.
- A new behavior has no test at the layer above that can reject a mistake.
- A test connects to a live printer, Home Assistant, RustFS, CloudNativePG, or identity issuer.
- A record or protocol change is blocked for lack of a browser test.
- The Compose sandbox is treated as the integration database. `cargo test` uses the disposable Postgres from [ADR 0005](../adr/0005-testing-trophy.md).

Reuse the shared Postgres and RustFS fixtures. Do not treat a green unit test of a pure function as coverage of the database.

In any test, also reject:

- A string search or pattern match used as the assertion, outside the two cases in [assert on values, not text](#assert-on-values-not-text).
- An expected value produced by the code under test, or an assertion on what a stand-in was configured to return.
- An assertion that only shows the call succeeded when the result is known.
- A test that passes with the production change reverted, or a pull request that does not say how its tests were seen to fail.
- A fixed delay, the wall clock or unseeded randomness.
- A script outside the suites offered as the proof of product behavior.

### Web component tests

Test a [Lit element](../adr/0008-frontend-composition.md#the-element-contract) by mounting its real tag with a fresh runtime, without its page, shell or Settings. Set public attributes and properties, find controls by role or label, and check the state a person is in or the published DOM event. Preserve the behaviors covered by existing tests. Exercise loading, empty, success, error, recovery and lost access where they apply. Change the identifier or remove the element to check that a late answer cannot replace the current record.

To check the built Filament app with the bare host and no shell, Settings or other app:

```sh
bun run build:bare
(cd e2e && bunx playwright test -c bare-host.filament.config.ts)
```

This suite checks lazy placement, style and script failure with reload recovery, and light DOM enforcement through the built manifest. Inventory navigation uses a guest fixture session and disposable catalog answers, not packaged authentication or an API service.

Bun preloads the happy-dom setup under `shared/web/__tests__/` for owner suites. Use Testing Library DOM and user-event with the real element. The shared fake API answers `fetch`; inject an API response, not a replacement component. The release composition suite under `host/web/workshop/` uses the real publications with a test import map resolver. Verify custom element registration, updates and disconnects in the harness before relying on them. Check layout, native focus and dialog behavior in Playwright.

Reject a web test when any of these are true:

- It finds an element by class name, markup structure, or an HTML substring, instead of by role or label.
- It asserts the wording of a message. Assert the state instead: the role shown, an ARIA state such as `aria-invalid` or `disabled`, a public attribute that names the error, or the detail of a published event. If the element exposes no such state, add it; do not read private state.
- It stubs the element under test, its runtime or its children instead of faking the API boundary.
- It needs the whole page to test one element, reads private state or calls a private method to simulate a user action.
- It asserts how something happened, such as how many requests were sent, when it could assert the outcome, such as the card being gone.
- It waits with a fixed delay instead of waiting for the result.
- It fakes a browser behavior the simulated DOM does not have. Native dialog Escape handling and focus trapping belong in Playwright.
- It was not seen to fail when the behavior it checks was broken.

Pure decision logic, such as request outcomes and provider drafts, is tested as plain functions without rendering.

A standard browser API, such as `navigator.credentials` for passkeys, is a contract like the HTTP API, and a unit test of plain functions may stand in for it. The stand-in only shows what our code asks of the browser and does with its answer, not that a real browser accepts it, so a Playwright scenario must exercise the real API as well. Pass the stand-in to the function under test as an argument; do not replace the browser's own object.

### Appearance

[ADR 0031](../adr/0031-figma-source-of-truth.md) makes the design file the source of truth for tokens and shared components. The first two checks cover color, type, spacing and radius. [#877](https://github.com/prism3d-app/prism3d/issues/877) tracks the remaining checks.

| Check | Proven by |
| --- | --- |
| The token stylesheet and `tokens.md` match the committed [Figma export](../design/figma-export.md) | `python3 -m tools.design.tokens check`, and the generator's tests under `tools/design/` |
| Element styles use tokens, not raw values | `python3 -m tools.ci.ratchet source` checks the [per-file budget](ci.md#ratchet); `tools/ci/tests/ratchet_styles_test.py` exercises the rules and budget updates |
| A shared element matches its Figma component | `sh e2e/run-components.sh` runs the [mapped states](#component-mappings) in the isolated owner suites against the committed [component spec](../design/figma-export.md#component-spec) |
| A pull request's visual changes | The [RWX render report](ci.md#visual-changes) compares main with the tested merge for web changes. Reproduce it locally with `sh e2e/run-visual.sh`. The [reviewer's verdict](ci.md#visual-review) is advice, not a gate. [Tooling tests](../../tools/ci/visual_review/tests/) exercise the rules and publication with report fixtures, not a live PR. |

- Do not add a screenshot baseline, committed or hosted, or compare a screen with a Figma frame by pixels.
- A check reads the committed export. It never contacts Figma.
- A happy-dom test cannot prove layout or a computed style. Those belong in Playwright.

### Component mappings

Map a real usage in `e2e/apps/<owner>/figma.browser.ts`. Use the built publication and deterministic
HTTP fixtures. Pass the owning tag, Figma variant and part locators to
[`checkComponent`](../../e2e/apps/figma/check.ts). A missing mapped variant, part or locator is a
broken test, not an unmapped design. New designs and app publications without a mapping are listed
in the output, not gated. The inventory distinguishes published tags from internal Lit elements.

Native controls inside Lit templates have no standalone tag. Map examples of shared and overridden
styles separately with [`checkControls`](../../e2e/apps/figma/controls.ts). It measures the same
control at rest, on hover, during a press, with keyboard focus and with `disabled`. Check both
`checked` or `aria-checked` values where applicable. These states check appearance, not permissions.

Hover and press use the real pointer, not classes or synthetic events. Check `:hover` before
mouse down and `:active` while held. Release off the control and its label, even if a measurement
fails, so a comparison cannot submit a form or change a selection. Move the pointer away before
checking keyboard focus. A text field can also match `:focus-visible` during a press.

| Owner mapping | Design coverage |
| --- | --- |
| [Filament](../../e2e/apps/filament/figma.browser.ts) | Empty inventory catalog link, Places and the place form: Action, Field, Checkbox, Chip |
| [Help](../../e2e/apps/help/figma.browser.ts) | Article and library retries: primary and secondary Action; search Field and article link Chip |
| [Printers](../../e2e/apps/printers/figma.browser.ts) | Fleet, local and Prusa editors, camera settings and timelapses: Action, Field, Checkbox, Toggle, Chip. Fleet status filters, card surface and identity, Wi-Fi Status chip and detail Reading tiles |
| [Projects](../../e2e/apps/projects/figma.browser.ts) | Import and detail: Action, Field, Checkbox, Chip and file type Badge |
| [Settings](../../e2e/apps/settings/figma.browser.ts) | Sign-in, release updates, member grants, contextual Help, connection and sensor controls: Toggle, Action, Checkbox, Field, Chip |

This samples each control, not every place an app uses it. Production has no controls. Compact
printer cards have no summary readings, so neither summary tile is mapped. The suite measures
the checked tick's size and paint; in forced colors the browser draws the native checkbox
instead. An input with no wrapping label has no group to measure; an ARIA name alone has no text
layer. Missing parts are reported, not replaced by test markup.

The [Field master](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1235-1077)
shows a 320 px example, not a maximum. Check the wrapping label and input with 320 px of
available space and at their normal desktop widths. The [Places form](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=505-5615)
and [printer editor](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=493-7055)
resize the field. Check entered [search queries](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=491-3785)
and [snapshot names](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=695-12456)
in ink separately from the muted empty state.

The isolated fleet reserves the workshop sidebar and page insets, not a fixed card width.
At 390, 820, 1280 and 1920 px the real grid produces 358, 376, 480 and 526⅔ px tracks.
[Compact](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=831-76170)
collapses the same cards. Also check the 492 px Compact component sample at a wider viewport.
The [Core card](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=490-50)
grew by 2 px when **Plate cleared** changed from 38 to 40 px. Check the primary Action,
not a fixed card height: the card grows with its contents.

Measure the [detail Reading tiles](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=1235-1080)
inside 480 px and 358 px printer cards. The isolated fleet has no sidebar, so check the actual
card width. The tiles fill their tracks on [wider cards](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=547-11870);
the master widths are not maximums. Match the [active nozzle](https://www.figma.com/design/E9YEKj0NUFqlP2XJBoXli2?node-id=547-9830)
while heating. The dot marks the active tool; the caption color reports heating, cooling or a steady temperature.

Only in the isolated test document, the suite requests reduced motion, disables animations and
transitions, waits for bundled Figtree and sets `text-rendering: geometricPrecision` on elements
and their pseudo-elements. Text-sized controls are measured with unhinted glyph advances so
the same CSS does not acquire different widths on Linux and macOS. A fixed Figma width is
still compared even when the control sizes itself to its text. Compare at full precision;
only after a fixed dimension fails, report its measured value to 0.1px in the budget.
This keeps a 1/64px glyph rounding difference from changing an existing entry.

The [measurement](../../e2e/apps/figma/measure.ts) takes geometry before substituting distinct colors
and font shorthands for all tokens, then removes the probe. The [comparison](../../e2e/apps/figma/compare.ts)
requires the same token, checks all padding sides, gap and corner radius in CSS pixels without
rounding, allows up to two pixels on fixed dimensions and ignores hug and fill dimensions.
See the [CI ratchet](ci.md#ratchet) before changing a mapping.
