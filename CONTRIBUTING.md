# Contributing

Start with [How to contribute](https://prism3d.app/developers/contribute/) for an overview or the [development guide](docs/development/README.md) for work in this checkout.

## Documentation

The [user guide](https://prism3d.app/docs/help/workshop/) and in-app Help share the same
[app-owned pages](docs/development/code-structure.md#publishing-help). Edit those pages once.
The [developer site](https://prism3d.app/developers/) is for integrations; its source is in
[`site/`](site/). Keep contributor material in [`docs/`](docs/README.md) and
[alpha installation and verification](deploy/alpha/README.md) with the deployment files.

## Changes

Open an issue before changing behavior. Use the issue templates. A pull request for a behavior change links that issue. Typo-only and formatting-only edits do not need an issue.

Fork the repository, branch from `main`, and open a pull request. `main` does not accept a direct push. The `scripts` check must pass. Force-pushes and branch deletion are blocked.

Include how you checked the change. If nothing could be run, say so. Update the docs in the same pull request when the change affects setup, testing, an ADR, or a design mandate.

## What not to send

Do not send printer access codes, tokens, passwords, or a copy of a private workshop. Do not vendor source from another project. PrintBuddy is AGPL and is a behavior reference only.

## License

By contributing, you agree that your contribution is licensed under the [GNU Affero General Public License v3.0 or later](LICENSE).
