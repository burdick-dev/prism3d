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

None.
