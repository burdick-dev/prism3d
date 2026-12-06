# The web app signs in through one OIDC issuer

- Status: accepted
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

The day-one issuer is Kanidm. The code speaks OIDC and does not special-case Kanidm. A signed-in user from that issuer may use the workshop. The app stores no password.

Sign-in protects the web app and its API. It does not decide whether a desktop slicer can reach a printer. The server still owns the printer connection. An unauthenticated request cannot watch or control a printer through Prism3D.

### Consequences

- Good, because one issuer covers the workshop, and social accounts can be attached there later without a change to Prism3D.
- Good, because a stolen browser session is not the same thing as a slicer talking to a printer.
- Bad, because the web app is unusable when the issuer is down.
- Bad, because day one has no role split. Every signed-in user of this issuer can operate the workshop.

### Confirmation

Review rejects a local password store, a hard-coded social provider, and an API route that reads or changes a printer without a signed-in user. Review also rejects a change that makes the printer protocol itself wait on that sign-in.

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

A group check, or a second issuer, is a later decision. It is not required for the first signed-in screen.

## Amendments

~~None.~~

### Amendment 1

- Date: 2026-12-06

These sentences are struck:

~~The day-one issuer is Kanidm. The code speaks OIDC and does not special-case Kanidm. A signed-in user from that issuer may use the workshop. The app stores no password.~~

~~Good, because one issuer covers the workshop, and social accounts can be attached there later without a change to Prism3D.~~

~~Bad, because day one has no role split. Every signed-in user of this issuer can operate the workshop.~~

~~Review rejects a local password store, a hard-coded social provider, and an API route that reads or changes a printer without a signed-in user.~~

~~A group check, or a second issuer, is a later decision. It is not required for the first signed-in screen.~~

Sign-in is a list of identity providers, edited in settings. An OIDC provider is an issuer URL, a client id, and a client secret. Any issuer works. The code does not name Kanidm or any other brand.

Apple and Google speak OIDC, so they are providers of that kind. GitHub's sign-in is OAuth 2.0, not OIDC, so it is a provider of that kind. The settings screen may offer those three as presets that fill the protocol fields. A preset is not a separate login implementation. The login screen shows the providers that are enabled.

The app stores no password. A signed-in user from an enabled provider may operate the workshop. There is still no role split.

The first provider may be supplied by deployment configuration so the instance can start. Providers added after that are settings.

Review rejects a local password store, a login implementation special-cased to one brand, and an API route that reads or changes a printer without a signed-in user. Review also rejects a change that makes the printer protocol itself wait on that sign-in.

### Amendment 2

- Date: 2026-12-06

These sentences are struck:

~~An unauthenticated request cannot watch or control a printer through Prism3D.~~

~~Review rejects a local password store, a login implementation special-cased to one brand, and an API route that reads or changes a printer without a signed-in user.~~

Sign-in is a switch stored by the printer service. It starts off. Providers can be saved while it is off, and the workshop stays open. Turning it on is refused until at least one provider is enabled. Turning it off leaves those providers in place and stops enforcing sign-in. While it is on, the last enabled provider cannot be turned off, and an unsigned request cannot read or change a printer. Deployment may still inject the first provider. It does not turn the switch on.

Review rejects a local password store, a login implementation special-cased to one brand, and, while sign-in is required, an API route that reads or changes a printer without a signed-in user. Review also rejects a change that makes the printer protocol itself wait on that sign-in.
