# TypeScript

TypeScript is the language of the web apps under `apps/*/web`, the release assembly under `host/web`, the libraries under `shared/web` and the Playwright scenarios under `e2e/`. It is not used for general build or CI tooling ([tooling languages](ci.md#tooling-languages)).

These rules start from the [Google TypeScript Style Guide](https://google.github.io/styleguide/tsguide.html). Where a rule here links to it, the reasoning there applies. Where the two differ, this guide wins and says so. Biome owns formatting, so Google's formatting rules do not apply. Layout, size limits and the element model are in [code structure](code-structure.md), and tests are in [testing](testing.md).

Existing code that predates a rule is fixed when it is next changed. A pull request must not add a new instance.

## The type system is the first test

- **No `any`.** Give the value its type, or use `unknown` and narrow it before use ([Google](https://google.github.io/styleguide/tsguide.html#any-type)). This includes test code. A fixture is built as the real type, not cast to it.
- **No type assertion without a reason.** `as` and `!` switch the compiler off for that expression ([Google](https://google.github.io/styleguide/tsguide.html#type-and-non-nullability-assertions)). Prefer a runtime check that narrows. When an assertion is the only way, such as a DOM lookup the test just rendered, a comment on the line says why it is safe.
- **No `as unknown as`** outside a test helper that builds a partial stand-in for a browser API. In production code it means the types are wrong; fix the types.
- **Annotate an object literal, do not assert it.** Write `const draft: SpoolDraft = { … }`, not `{ … } as SpoolDraft`, so a renamed or extra field is an error ([Google](https://google.github.io/styleguide/tsguide.html#type-assertions-and-object-literals)).
- **No `@ts-ignore`, `@ts-expect-error` or `@ts-nocheck`** ([Google](https://google.github.io/styleguide/tsguide.html#ts-ignore)). Unlike Google, this guide has no exception for tests.
- **No wrapper or empty-object types.** Use `string`, `number` and `boolean`, never `String`, `Number`, `Boolean` or `Object`. Use `unknown`, `Record<string, T>` or `object` instead of `{}` ([Google](https://google.github.io/styleguide/tsguide.html#wrapper-types)). Do not use `Function` as a type; write the signature.
- **Use the simplest type that says it.** An interface for an object shape, a type alias for a union or tuple. A mapped or conditional type needs to remove real duplication ([Google](https://google.github.io/styleguide/tsguide.html#mapped-and-conditional-types)).
- **Mark what does not change.** `const` by default, `readonly` on fields and on array and record parameters a function does not modify.

## Model state so wrong states do not compile

- **A state is a discriminated union**, not a set of booleans or optional fields that must agree. `{ status: "loading" } | { status: "failed"; code: ErrorCode } | { status: "ready"; spools: Spool[] }` cannot be loading and failed at once.
- **A fixed set of values is a union of string literals**, such as `type Protocol = "moonraker" | "bambu"`. Do not declare an `enum`. This is stricter than Google, which allows a plain `enum`; a union needs no runtime object and is what the HTTP contracts already send.
- **Every `switch` over a union is exhaustive.** End it with a `default` that assigns the value to `never`, so adding a member is a compile error where it is not handled. Google requires the `default` ([Google](https://google.github.io/styleguide/tsguide.html#switch-statements)); this guide requires it to prove exhaustiveness.
- **An identifier or a unit is not a bare `string` or `number` across a module boundary.** Give a spool code, a printer id or a weight in grams a named type, and convert at the edge.
- **Absent is `null` in data and `undefined` for an omitted argument.** A type alias does not include `| null`; add it where the alias is used ([Google](https://google.github.io/styleguide/tsguide.html#nullableundefined-type-aliases)). Compare with `===`, except `== null` to accept both `null` and `undefined` ([Google](https://google.github.io/styleguide/tsguide.html#equality-checks)).

## Data that crosses a boundary

- **Nothing from outside is trusted to have its type.** An HTTP answer, a WebSocket message, `localStorage`, a URL parameter and a `postMessage` payload arrive as `unknown`. Check the shape in one function at the boundary and return the typed value or a typed failure. Do not cast `await response.json()`.
- **A failure the screen handles is a value.** A refused request, a lost session or a validation answer is part of the function's return type, with the server's `code`. Unlike Google, which prefers exceptions throughout, this guide keeps `throw` for a bug or a broken invariant, where there is nothing for the caller to decide.
- **Only throw `Error`**, created with `new`, and reject a promise only with an `Error` ([Google](https://google.github.io/styleguide/tsguide.html#only-throw-errors)). Catch as `unknown`. An empty `catch` needs a comment that says why nothing is done ([Google](https://google.github.io/styleguide/tsguide.html#empty-catch-blocks)).
- **Never put a message from a server, a printer or a model on the screen as markup.** Render it as text, and never log or display a credential.

## Promises and effects

Google's guide says little here. These rules are this repository's.

- **Every promise is awaited, returned or explicitly handled.** A promise left floating loses its failure. When work is deliberately not awaited, `void` it and handle its rejection inside.
- **Whatever is started is stopped.** A subscription, timer, listener or request begun by an element or effect is released when it disconnects or its record changes. Pass an `AbortSignal` to a request that can be superseded.
- **A late answer never replaces a newer one.** Check that the answer still belongs to the current record before using it.
- **No fixed delays** to wait for something. Wait for the event or the state.

## Modules

- **Named exports only**, no default export ([Google](https://google.github.io/styleguide/tsguide.html#exports)). A tool that requires a default export, such as a Vite or Playwright configuration file, is the exception.
- **Export only what another module uses**, and never `export let` ([Google](https://google.github.io/styleguide/tsguide.html#mutable-exports)).
- **Use `import type`** for a symbol used only as a type ([Google](https://google.github.io/styleguide/tsguide.html#import-type)).
- **No `namespace`, no `require`, no class used only to hold statics** ([Google](https://google.github.io/styleguide/tsguide.html#use-modules-not-namespaces)).
- **No import from another app's folder** ([code structure](code-structure.md#what-review-rejects)).

## Names and comments

- `UpperCamelCase` for types and components, `lowerCamelCase` for values and functions, `CONSTANT_CASE` only for module-level constants. Treat an acronym as a word: `loadHttpUrl` ([Google](https://google.github.io/styleguide/tsguide.html#rules-by-identifier-type)).
- A name says what the thing is in the workshop's terms. No abbreviations a new reader must decode, no `I` prefix on interfaces, no leading underscore for private members.
- A comment says why, or what a reader cannot see from the code. Do not restate the name or the type ([Google](https://google.github.io/styleguide/tsguide.html#make-comments-that-actually-add-information)).
- **Name policy numbers and their units.** Give timeouts, retry budgets and size limits a name such as `REQUEST_TIMEOUT_MS`, and say why the policy uses that value. Don't name incidental arithmetic or independently known [test values](testing.md#assert-on-values-not-text) to satisfy a lint.
- **Use typed values for decisions.** Model states, actions and error reasons with literal unions. Keep their rendered messages separate; renaming a sentence must not change which action the code takes.

## Suppressions

A `biome-ignore` names the rule and gives the reason on the same line, as [code structure](code-structure.md#limits) requires. A suppression without a reason, or one that covers a whole file, is rejected.

## What is enforced

| Rule | Enforced by |
| --- | --- |
| `strict`, unused locals and parameters, no switch fall-through, `override` on an overriding member, index-signature access by brackets, a return on every path, exact optional properties, indexed access that may be `undefined` | `tsc`, through `shared/web/tsconfig.json` and `e2e/tsconfig.json` |
| Formatting, import order, function length and complexity, the recommended lint rules, which include no `!` assertion | Biome, through `biome.json`, with `--error-on-warnings` in CI |
| No `enum`, no `namespace`, no default export outside a tool's configuration file | Biome, through `biome.json` |
| Everything else in this guide | Review |

When a rule here gains a compiler option or a Biome rule that enforces it, turn it on in the same pull request that removes the last violation, and move the rule up this table.

## What review rejects

- `any`, a suppression of the type checker, or an `as` or `!` with no reason on the line.
- `as unknown as` in production code.
- A cast of parsed JSON or any other outside data to a type, without a check.
- State held as booleans or optional fields that can disagree.
- A `switch` over a union with no `never` check in its `default`.
- A new `enum`, default export, `namespace` or `export let`.
- A floating promise, or a subscription, timer or request with no release.
- A handled failure reported by `throw`, or a thrown value that is not an `Error`.
- A `biome-ignore` with no reason.
