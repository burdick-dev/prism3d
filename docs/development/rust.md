# Rust

Rust is the language of the services and libraries under `crates/`, `host/service/`, `storage/service/` and `apps/*/service/`, and of their tests.

These rules start from the [Google Rust Style Guide](https://google.github.io/styleguide/rustguide.html) and Microsoft's [Pragmatic Rust Guidelines](https://microsoft.github.io/rust-guidelines/), which both build on the [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/). Where a rule here links to one of them, the reasoning there applies. Where they differ from this guide, this guide wins and says so. `rustfmt` owns formatting. Layout, module ownership and size limits are in [code structure](code-structure.md), and tests are in [testing](testing.md).

Existing code that predates a rule is fixed when it is next changed. A pull request must not add a new instance.

## Unsafe

The workspace forbids `unsafe` code, and there is none. Safe Rust is the default answer, not the first attempt.

- **Do not write `unsafe` when safe code can do the job** ([Google](https://google.github.io/styleguide/rustguide.html#unsafe-code)). The only reasons that can justify it are a foreign or platform call with no safe binding, a measured performance need, or an abstraction that cannot be built otherwise ([M-UNSAFE](https://microsoft.github.io/rust-guidelines/guidelines/correctness/#M-UNSAFE)). Shortening safe code, or getting past a `Send` bound or a lifetime, is never a reason.
- **Look for a maintained crate first.** A dependency that already wraps the call safely is preferred to new `unsafe` here.
- **A pull request that needs `unsafe` says so in its description** and does all of the following in the same change:
  - Puts the `unsafe` in one small module of one crate, behind a safe function. Nothing outside that module can cause undefined behavior through it ([M-UNSOUND](https://microsoft.github.io/rust-guidelines/guidelines/correctness/#M-UNSOUND)).
  - Lowers the lint to `deny` for that crate only, and marks the module `#[expect(unsafe_code, reason = "…")]`. The workspace setting stays `forbid`.
  - Writes a `// SAFETY:` comment above every `unsafe` block and `unsafe impl` that says why the requirements hold here, and a `# Safety` section on every `unsafe fn` and trait that says what the caller must guarantee.
  - Records why safe code would not do, with the benchmark when the reason is speed.
  - Tests the module under Miri, including inputs meant to break it, and adds that run to CI.
  - Turns on `clippy::undocumented_unsafe_blocks` and `unsafe_op_in_unsafe_fn` for the crate.
- **Mark a function `unsafe` only when misuse can cause undefined behavior**, not because it is dangerous in some other way ([M-UNSAFE-IMPLIES-UB](https://microsoft.github.io/rust-guidelines/guidelines/correctness/#M-UNSAFE-IMPLIES-UB)).

## Errors and panics

- **A failure the caller can act on is a `Result`.** Refused input, a missing record, an unreachable printer and a rejected query are expected, and each has a typed error ([Google](https://google.github.io/styleguide/rustguide.html#reporting-errors)).
- **A panic means a bug** ([M-PANIC-IS-STOP](https://microsoft.github.io/rust-guidelines/guidelines/correctness/#M-PANIC-IS-STOP)). Nothing a person, a printer, a file or another service sends may reach one. Outside tests, do not use `unwrap`, `todo!`, `unimplemented!`, slice indexing that can go out of range, or arithmetic that can overflow on outside data.
- **`expect` states the invariant.** Use it only where the types cannot express why the value is there, and write the reason it holds, not what failed: `.expect("the router registers this extension at startup")` ([Google](https://google.github.io/styleguide/rustguide.html#prefer-expect-over-unwrap), [M-PANIC-MESSAGE](https://microsoft.github.io/rust-guidelines/guidelines/correctness/#M-PANIC-MESSAGE)). Prefer a type that makes the case impossible.
- **Match, do not check then unwrap** ([Google](https://google.github.io/styleguide/rustguide.html#prefer-pattern-matching-over-check-then-unwrap)).
- **Each module has its own error enum**, derived with `thiserror`, with a variant per failure a caller can tell apart and the cause kept as `#[source]`. Do not use `anyhow`, `Box<dyn Error>` or a `String` as an error, and do not keep one error enum for unrelated operations. This differs from Microsoft, which prefers [error structs](https://microsoft.github.io/rust-guidelines/guidelines/libs/ux/#M-ERRORS-CANONICAL-STRUCTS) and lets applications use `anyhow`: tests here assert the variant ([values, not text](testing.md#assert-on-values-not-text)), so the variant must exist.
- **Convert with `From` and `?`**, not `map_err` at every call ([M-FROM-ERROR](https://microsoft.github.io/rust-guidelines/guidelines/libs/ux/#M-FROM-ERROR)). Never discard a cause with `map_err(|_| …)` or `.ok()`.
- **A handler returns `ApiError`** and never builds a status itself ([code structure](code-structure.md#server-modules)). The answer carries a stable `code`. The message is for a person and is not a contract.
- **Do not catch a panic to continue**, and never read through a poisoned lock ([Google](https://google.github.io/styleguide/rustguide.html#handling-poison)).

## Types

- **Make a wrong value fail to compile.** Parse outside data into a type once, at the boundary, and pass the type inward. A function that takes the parsed type does not validate again.
- **An identifier or a unit is a newtype**, not a bare `Uuid`, `String`, `i64` or `f64`. A spool id cannot be passed as a printer id, or grams as millimetres ([Google](https://google.github.io/styleguide/rustguide.html#newtypes-versus-type-aliases)).
- **A newtype guards its invariant.** If not every inner value is valid, the constructor is fallible (`TryFrom`, `FromStr`), the field is private and there is no `From` that skips the check ([M-STRONG-TYPES-GUARD](https://microsoft.github.io/rust-guidelines/guidelines/libs/resilience/#M-STRONG-TYPES-GUARD)).
- **A fixed set of values is an `enum`**, not a string or a pair of booleans. Prefer an enum to a `bool` parameter whose meaning is not obvious at the call ([Google](https://google.github.io/styleguide/rustguide.html#prefer-enum-over-bool-in-apis)).
- **Match every variant of an enum this workspace owns.** No `_` arm, so a new variant is a compile error where it is not handled. A new `match` on the printer protocol still belongs only in `printers/protocol.rs`.
- **Convert numbers with `From` or `TryFrom`.** `as` between numeric types silently truncates, wraps or loses sign. Use it only for a widening the compiler cannot express, with a comment.
- **Use the standard type for the job**: `Path` for a path, `Duration` for a span of time, `IpAddr` for an address ([M-STRONG-TYPES](https://microsoft.github.io/rust-guidelines/guidelines/libs/resilience/#M-STRONG-TYPES)).
- **Mark `#[must_use]`** on a function whose result must not be dropped and on a type that does nothing until used ([Google](https://google.github.io/styleguide/rustguide.html#must_use-on-functions)).
- **Borrow by default.** Take `&str`, `&[T]` and `&T`, not `&String`, `&Vec<T>` or `&Box<T>` ([Google](https://google.github.io/styleguide/rustguide.html#accept-flexible-references-for-immutable-data)). Reach for `Arc` when ownership is really shared, not to quiet the borrow checker ([Google](https://google.github.io/styleguide/rustguide.html#avoid-rc-and-arc)).
- **A trait exists for a second implementation or a test stand-in**, not to organize code ([Google](https://google.github.io/styleguide/rustguide.html#when-to-define-a-trait-versus-an-inherent-implementation)).
- **A type that holds a secret has a hand-written `Debug`** that leaves it out, and a test that proves it ([M-PUBLIC-DEBUG](https://microsoft.github.io/rust-guidelines/guidelines/universal/#M-PUBLIC-DEBUG)).

## Async and concurrency

Google's guide has no general async rules. These follow Microsoft's where linked and are otherwise this repository's.

- **Never block the runtime.** No blocking file, network or process call, `std::thread::sleep` or long computation inside `async` code. Use the async API or `spawn_blocking`, and yield inside long CPU work ([M-YIELD-POINTS](https://microsoft.github.io/rust-guidelines/guidelines/performance/#M-YIELD-POINTS)).
- **Never hold a lock across `.await`.** Take what is needed, drop the guard, then await. Use a `std::sync` lock for short critical sections and a Tokio lock only when the guard must cross an await by design.
- **Every call that leaves the process has a timeout**: a printer, Home Assistant, a provider, object storage. A peer that stops answering must not hold a task or a request forever.
- **Every spawned task has an owner** that holds its handle and stops it on shutdown or when its subject goes away. No task is spawned and forgotten. One task per printer talks to that printer ([code structure](code-structure.md#server-modules)).
- **Channels are bounded**, and the code says what happens when one is full: wait, drop the oldest, or refuse. An unbounded channel needs a stated reason why its sender cannot outrun its receiver.
- **Assume any `.await` can be the last.** A future can be dropped at an await when a request is cancelled or a `select!` branch loses. Do not leave a half-applied change behind one; put the steps in a transaction or make the next run repair them.
- **Futures are `Send`** ([M-TYPES-SEND](https://microsoft.github.io/rust-guidelines/guidelines/libs/interop/#M-TYPES-SEND)). Write `async fn`, not a function returning `impl Future`, unless a trait requires it ([M-ASYNC-FN](https://microsoft.github.io/rust-guidelines/guidelines/libs/ux/#M-ASYNC-FN)).
- **Time comes from the Tokio clock** in anything a test advances, so periodic work can be tested without waiting.

## Data and the outside world

- **SQL takes bound parameters.** Never build a query with `format!` or string concatenation from a value. Only a module's `store` reads or writes its tables. See [data-owner queries](owner-queries.md) for SeaQuery and backend-specific exceptions.
- **Anything from outside is untrusted until parsed**: a request body, a printer message, a file, a model's answer, a header from a proxy. Bound its size before reading it.
- **Log with `tracing` fields, not formatted strings**, so a value can be searched and redacted ([M-LOG-STRUCTURED](https://microsoft.github.io/rust-guidelines/guidelines/universal/#M-LOG-STRUCTURED)). No `println!`, `eprintln!` or `dbg!` in a service ([M-LOG-NOT-PRINT](https://microsoft.github.io/rust-guidelines/guidelines/libs/resilience/#M-LOG-NOT-PRINT)).
- **Never log or return a credential**, an access code, a token, a session cookie or the contents of a person's file.
- **A number with a meaning has a name.** A timeout, a size limit or a retry count is a named constant with a comment that says why that value ([M-DOCUMENTED-MAGIC](https://microsoft.github.io/rust-guidelines/guidelines/universal/#M-DOCUMENTED-MAGIC)).
- **Use typed values for decisions.** Model states, actions and error reasons with enums or other domain types, not rendered messages. Use unit-bearing types such as `Duration` for policy values when available. Keep independently known [test values](testing.md#assert-on-values-not-text) separate from production policy constants.

## Lints and suppressions

- **Fix the finding.** Do not raise a threshold in `clippy.toml` or remove a lint from `[workspace.lints]` to land a change.
- **Suppress with `#[expect(lint, reason = "…")]`, not `#[allow]`** ([M-LINT-OVERRIDE-EXPECT](https://microsoft.github.io/rust-guidelines/guidelines/universal/#M-LINT-OVERRIDE-EXPECT)). `expect` fails the build once the finding is gone, so a stale suppression cannot stay. Put it on the smallest item, never on a crate or module for convenience.
- **Every crate inherits the workspace lints** with `[lints] workspace = true`.

## Documentation and names

- **A public item has a doc comment** whose first sentence says what it does. Add `# Errors` when it returns `Result`, `# Panics` when it can panic and `# Safety` when it is `unsafe` ([M-CANONICAL-DOCS](https://microsoft.github.io/rust-guidelines/guidelines/docs/#M-CANONICAL-DOCS)).
- **A comment says why**, or what a reader cannot see. Do not repeat the name, and do not describe how the code came to be ([M-NO-META-DESIGN-DOCUMENTATION](https://microsoft.github.io/rust-guidelines/guidelines/ai/#M-NO-META-DESIGN-DOCUMENTATION)).
- **Names follow the standard library**: `as_`, `to_` and `into_` conversions, `new` and `try_new` constructors, `foo()` and `set_foo()` accessors ([Google](https://google.github.io/styleguide/rustguide.html#naming-methods)).
- **Names use the workshop's words** and no abbreviation an outsider would not know ([Google](https://google.github.io/styleguide/rustguide.html#avoid-abbreviations)). Avoid `Manager`, `Service`, `Helper` and `Util` as the name of a type or module ([M-WEASEL-WORDS](https://microsoft.github.io/rust-guidelines/guidelines/universal/#M-WEASEL-WORDS)).
- **No glob imports** outside a test module's `use super::*` ([Google](https://google.github.io/styleguide/rustguide.html#dont-use-glob-imports)).

## Dependencies

- **A new crate needs a reason in the pull request**: what it does that the standard library and the current dependencies do not, who maintains it, and whether it contains `unsafe` or a build script.
- **Stable Rust only**, on the toolchain in `rust-toolchain.toml` ([Google](https://google.github.io/styleguide/rustguide.html#no-unstable-features)).
- **Features are additive** ([M-FEATURES-ADDITIVE](https://microsoft.github.io/rust-guidelines/guidelines/libs/building/#M-FEATURES-ADDITIVE)). Test helpers stay in `test-support` or behind a test-only feature, never in a release build ([M-TEST-UTIL](https://microsoft.github.io/rust-guidelines/guidelines/libs/resilience/#M-TEST-UTIL)).
- **Do not vendor or copy another project's source** ([development](README.md#authority)).

## What is enforced

| Rule | Enforced by |
| --- | --- |
| No `unsafe` | `unsafe_code = "forbid"` in `[workspace.lints.rust]` |
| Formatting | `cargo fmt --check` |
| Clippy's default lints, as errors | `cargo clippy --all-targets -- -D warnings` |
| Function length, complexity, nesting, arguments and boolean parameters | Clippy, through `clippy.toml` and `[workspace.lints.clippy]` ([limits](code-structure.md#limits)) |
| Everything else in this guide | Review |

When a rule here gains a lint that enforces it, turn the lint on in the same pull request that removes the last violation, and move the rule up this table.

## What review rejects

- `unsafe` without everything in [Unsafe](#unsafe), or a weaker workspace lint.
- `unwrap`, `todo!`, `unimplemented!` or an unexplained `expect` outside tests, or a panic that outside input can reach.
- An error that is a string, `anyhow` or `Box<dyn Error>`, or a cause thrown away.
- A bare `Uuid`, `String` or number for an identifier or unit across a module boundary, or a newtype whose check can be skipped.
- A `_` arm on an enum this workspace owns, or a numeric `as` that can lose data.
- Blocking work in `async` code, a lock held across `.await`, an outside call with no timeout, a task with no owner, or an unbounded channel with no reason.
- SQL built from a value, or outside data used before it is parsed and bounded.
- A credential in a log, an error or a `Debug` output.
- `#[allow]` where `#[expect]` with a reason would do, or a suppression wider than the item.
- A new dependency with no stated reason.
