# The web app signs in through one OIDC issuer

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Who must sign in before using the Prism3D web app, and where do those identities come from?

## Decision Drivers

- A desktop slicer can reach a printer without Prism3D. The web app cannot be left open on that account.
- The workshop does not need its own password database.
- Aurora already uses Kanidm at `idm.aurora.burdick.io` as the OIDC issuer for other services.
- Apple, Google, X, and GitHub are identities a person already has. They are not five login implementations this app needs on day one.

## Considered Options

- One configured OIDC issuer, with no local passwords
- Local usernames and passwords
- A separate social-login integration for each of Apple, Google, X, and GitHub
- No sign-in, relying on the private network

## Decision Outcome

Chosen option: "One configured OIDC issuer, with no local passwords", because the estate already has an issuer and the app should not collect passwords.

Sign-in is a list of identity providers, set in deployment configuration: Helm values or the Compose environment. It is not edited in settings. An OIDC provider is an issuer URL, a client id, and a client secret. Any issuer works. The code does not name Kanidm or any other brand.

Apple and Google speak OIDC, so they are providers of that kind. GitHub's sign-in is OAuth 2.0, not OIDC, so it is a provider of that kind. Deployment configuration may name those three as presets that fill the protocol fields. A preset is not a separate login implementation. The login screen shows each configured provider.

The app stores no password. A signed-in user from a configured provider may operate the workshop. There is no role split.

With at least one provider configured, sign-in is required: an unsigned request cannot read or change a printer. With none configured, the service refuses to start, unless its deployment configuration explicitly turns sign-in off. Only then does it run open, and its screens say so. Running open is a choice written in the deployment, never a default.

One sign-in covers everything Prism3D serves on its origin, the bundled filament app included: moving from the workshop to filament never asks again ([ADR 0022](0022-filament-product.md)). The filament app run on its own signs people in with the same code and its own configuration.

Sign-in protects the web app and its API. It does not decide whether a desktop slicer can reach a printer. The server still owns the printer connection. Integrations that call the public filament API do not sign in as people; they use client credentials the filament service issues ([ADR 0021](0021-public-filament-api.md)).

### Consequences

- Good, because a stolen browser session is not the same thing as a slicer talking to a printer.
- Bad, because the web app is unusable when the issuer is down.

### Confirmation

Review rejects a local password store, a login implementation special-cased to one brand, providers edited in settings, a service that runs open without its deployment saying so, and, while sign-in is required, an API route that reads or changes a printer without a signed-in user. Review also rejects a change that makes the printer protocol itself wait on that sign-in.

## Pros and Cons of the Options

### One configured OIDC issuer, with no local passwords

- Good, because it matches the issuer the cluster already uses.
- Bad, because a second workshop outside that issuer needs its own configuration.

### Local usernames and passwords

- Good, because the app would sign in with the issuer stopped.
- Bad, because Prism3D would then store and reset passwords.

### A separate social-login integration for each of Apple, Google, X, and GitHub

- Good, because a person could use an account they already have, directly.
- Bad, because each provider is a different protocol, consent screen, and outage, inside an app that only needed one issuer.

### No sign-in, relying on the private network

- Good, because the first screen would be smaller.
- Bad, because anyone who can open the address could control the workshop.

## More Information

[ADR 0011](0011-settings.md) records where settings are stored. Sign-in is deployment configuration, not a setting.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
