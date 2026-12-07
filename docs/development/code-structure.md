# Code structure

These are the rules reviewers apply to how code is laid out. Linters and CI enforce the limits that can be measured. The rest is judged in review, before style comments, against the reasons below.

## Limits

CI fails when a limit is passed. Do not raise a limit to fit a change. Split the code instead.

| What | Limit | Enforced by |
| --- | --- | --- |
| Rust function | 80 lines, cognitive complexity 20, nesting depth 4, 6 arguments | Clippy, through `clippy.toml` and `[workspace.lints]` |
| Rust source file | 400 lines | `scripts/size-budget.sh` |
| Web function or component | 80 lines, cognitive complexity 15 | Biome, through `biome.json` |
| Web TypeScript file | 250 lines | `scripts/size-budget.sh` |
| Web CSS file | 300 lines | `scripts/size-budget.sh` |

Files already over a limit are listed in `scripts/size-budget.txt` and may only shrink. Tests are exempt from the file limit, but not from the function limit.

An exemption is written where it applies, with its reason and the change that removes it. Examples are a `biome-ignore` with a reason, or an `overrides` entry in `biome.json`. An exemption with no reason is rejected in review.

## Server modules

The server is grouped by domain, and each module has one job.

| Module | Owns |
| --- | --- |
| `app` | Shared state, the router, and which routes need a session. No domain logic. |
| `error` | `ApiError`. A handler returns it instead of building a status, and every 500 is logged where it is created. |
| `pages` | The screens: the built web app, or a plain fallback page when it has not been built. |
| `sign_in` | Identity providers, the login flow, the session cookie, and the sign-in policy. |
| `printers` | Printers: their protocol, their session, what they report, how they are stored, and their API. |

Inside `printers`:

- `protocol` lists the protocols. A new protocol is one `Protocol` variant, one module beside `moonraker`, and a migration that allows the new value. Handlers, the session, and the store do not change.
- `status` is what a printer reports, in terms that do not depend on its protocol. Protocol modules translate into these types. Nothing outside a protocol module sees a Moonraker object name.
- `session` owns a printer's connection. There is one task per printer, and only that task talks to the printer.
- `store` is the only code that reads or writes the `printers` table.
- `http` holds the handlers. They validate input, call `store` and `protocol`, and answer. They hold no SQL and no protocol details.

## What review rejects

- A handler that runs SQL itself, or builds a protocol request.
- A protocol detail, such as a Moonraker object name or a Bambu field, outside that protocol's module.
- A module or component with two jobs. If describing what it owns needs "and" between unrelated things, it is two modules.
- A new `match` on the protocol outside `printers/protocol.rs`.
- A 500 returned without going through `ApiError`, which means it is not logged.
- A web screen component that fetches, polls, and renders. Data loading belongs in a hook or a request module, and the component renders.
- Copying a helper instead of moving it somewhere both callers can use it.

## Why

These rules keep each part replaceable on its own. A second protocol should not touch sign-in. A settings section should not touch the workshop screen. The service should stay easy to read when there are many printers and many screens. The aim is the same as SOLID's single responsibility and CUPID's domain-based, composable properties, applied to this code rather than as general slogans.
