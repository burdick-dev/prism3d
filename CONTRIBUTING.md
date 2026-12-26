# Contributing

You can help Prism3D by improving documentation, reproducing a bug, or contributing a fix or feature. You do not need a printer or access to a real workshop to get started.

[Choose work](#choose-work) · [Report a bug or propose a change](#report-a-bug-or-propose-a-change) · [Set up and test locally](#set-up-and-test-locally) · [Open a pull request](#open-a-pull-request) · [Documentation](#documentation) · [Conduct and license](#conduct-and-license)

## Choose work

Browse the [open issues](https://github.com/burdick-dev/prism3d/issues) or look for a [`good first issue`](https://github.com/burdick-dev/prism3d/labels/good%20first%20issue). Comment if you want to work on an issue so we can coordinate.

Open an issue before changing behavior and agree on the scope before starting a large change. Typo-only and formatting-only edits do not need an issue.

## Report a bug or propose a change

Search the open issues before using the [bug or change form](https://github.com/burdick-dev/prism3d/issues/new/choose). For a bug, give the Prism3D version, relevant setup, and the smallest steps that reproduce it. For a change, describe the problem and what a useful outcome would look like.

For setup or usage questions, start with the [user guide](https://prism3d.app/docs/help/workshop/). For a suspected vulnerability, follow [the security policy](SECURITY.md) instead of opening a public bug report.

## Set up and test locally

Install Git, Rust via `rustup`, Python 3.11.4 or later, [`just`](https://just.systems/), and the [documented Node.js and Bun versions](docs/development/ci.md#public-site-and-release-delivery). If you use `mise`, the checkout pins `just` for you.

From the repository root:

```sh
just setup
just web printers
```

This installs the locked Bun dependencies, checks the Rust toolchain, and runs the Printers web checks without starting a workshop. Choose [the checks that match your change](docs/development/ci.md#local-preflight); the example is not a substitute for Rust or browser tests when those are affected. To try the app itself, see [Run from source](https://prism3d.app/developers/contribute/#compose).

## Open a pull request

1. Fork the repository, create a focused branch from the latest upstream `main`, and open a pull request against `burdick-dev/prism3d:main`.
2. Link the issue for a behavior change. Describe what changed, list the checks you ran and their results, and say what you could not run. Include a regression test where applicable and update the affected docs.
3. Expect review to focus on scope, correctness, and evidence that the change works. A maintainer merges to `main`; do not push to `main` directly.

For a fork PR, a maintainer may need to approve GitHub Actions and must review and start the [RWX run](docs/development/ci.md#fork-pull-requests) for each new head. Report what you checked locally while the hosted runs are pending. You do not need project CI credentials to run the local checks.

Keep printer access codes, tokens, passwords, personal information, and private workshop data out of issues, PRs, and fixtures. Do not vendor source from another project. PrintBuddy and Bambuddy are behavior references only.

## Documentation

The [user guide](https://prism3d.app/docs/help/workshop/) and in-app Help share the same
[app-owned pages](docs/development/code-structure.md#publishing-help). Edit those pages once.
The [developer site](https://prism3d.app/developers/) is for integrations; its source is in
[`site/`](site/). Keep contributor material in [`docs/`](docs/README.md) and
[alpha installation and verification](deploy/alpha/README.md) with the deployment files.

## Conduct and license

Follow the [Code of Conduct](CODE_OF_CONDUCT.md) in issues, pull requests, and other project spaces.

By contributing, you agree that your contribution is licensed under the [GNU Affero General Public License v3.0 or later](LICENSE).
