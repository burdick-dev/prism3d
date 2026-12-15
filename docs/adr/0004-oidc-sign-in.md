# The web app signs in through providers linked to local profiles

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Who must sign in before using the Prism3D web app, where do those identities come from, and how does a deployment know who belongs to it?

## Decision Drivers

- A desktop slicer can reach a printer without Prism3D. The web app cannot be left open on that account.
- The workshop does not need its own password database.
- Aurora already uses Kanidm at `idm.aurora.burdick.io` as the OIDC issuer for other services.
- Apple, Google, X, and GitHub are identities a person already has. They are not five login implementations this app needs on day one.
- A public provider such as Google accepts anyone. Being able to sign in there does not make a person part of the workshop.
- Prism3D stores no email address, real name or picture.

## Considered Options

- Local profiles, each linked to provider sign-ins, joined with a one-time code
- One configured OIDC issuer, and anyone it accepts may operate the workshop
- An allow list of email addresses or domains for each provider
- Local usernames and passwords
- A separate social-login integration for each of Apple, Google, X, and GitHub
- No sign-in, relying on the private network

## Decision Outcome

Chosen option: "Local profiles, each linked to provider sign-ins, joined with a one-time code", because a provider proves who someone is without Prism3D keeping a password, and only a code from someone already in decides that they belong.

**Providers:**
- Sign-in is a list of identity providers, set in deployment configuration: Helm values or the Compose environment. It is not edited in settings. An OIDC provider is an issuer URL, a client id, and a client secret. Any issuer works. The code does not name Kanidm or any other brand.
- Apple and Google speak OIDC, so they are providers of that kind. GitHub's sign-in is OAuth 2.0, not OIDC, so it is a provider of that kind. Deployment configuration may name those three as presets that fill the protocol fields. A preset is not a separate login implementation. The login screen shows each configured provider.
- With at least one provider configured, sign-in is required: an unsigned request cannot read or change a printer. With none configured, the service refuses to start, unless its deployment configuration explicitly turns sign-in off. Only then does it run open, and its screens say so. Running open is a choice written in the deployment, never a default.

**Profiles:**
- A person is a local profile: an opaque id and a name the person chooses. It holds no email address, real name or picture, and Prism3D asks the provider for none.
- A profile has one or more linked sign-ins. A linked sign-in is a provider's issuer and its subject, the opaque account id the provider gives. Signing in finds the linked sign-in, and through it the profile.
- A signed-in person can link another provider to their profile by signing in with it, and can unlink one while another remains.
- A provider identity linked to no profile is refused, unless it brings a valid code.

**Codes:**
- While no profile exists, the service prints a setup code in its log at start, such as `Setup code: 7KQ-M2R-X9T`. The first person signs in with any configured provider and enters it, and that makes the first profile. The code works once, and never after a profile exists.
- A signed-in person can create an invite code. Whoever signs in with any configured provider and enters it gets a new profile. An invite code works once, ends after seven days, and can be withdrawn before then.
- How a deployment recovers when no one can sign in any more is a later decision.

**Who may do what:**
- Every profile may operate the workshop, invite people and remove any profile. There is no role split yet. Roles, such as one that can watch prints but not start them, come in a later decision.
- Removing a profile ends its sessions and removes its linked sign-ins.

**Across the bundle:**
- One sign-in covers everything Prism3D serves on its origin, the bundled filament app included: moving from the workshop to filament never asks again ([ADR 0022](0022-filament-product.md)). Bundled, the profiles are Prism3D's. The filament app run on its own keeps its own profiles, with the same code and its own configuration.
- Sign-in protects the web app and its API. It does not decide whether a desktop slicer can reach a printer. The server still owns the printer connection. Integrations that call the public filament API do not sign in as people; they use client credentials the filament service issues ([ADR 0021](0021-public-filament-api.md)).

### Consequences

- Good, because a stolen browser session is not the same thing as a slicer talking to a printer.
- Good, because a public provider can be offered without letting in everyone who has an account there.
- Good, because Prism3D holds no name, email address or picture. It keeps only each provider's account id, which the provider can tie to an account: a GitHub account id, for one, is public.
- Good, because a person keeps one profile whichever of their accounts they sign in with.
- Bad, because the web app is unusable when every provider a person has linked is down.
- Bad, because a new person needs a code from someone already in before they can sign in.
- Bad, because, until roles exist, anyone signed in can remove anyone else.

### Confirmation

Review rejects:
- a local password store, a login implementation special-cased to one brand, and providers edited in settings;
- storing an email address, real name or picture from a provider, or asking the provider for them;
- a service that runs open without its deployment saying so;
- while sign-in is required, an API route that reads or changes a printer without a signed-in profile;
- a change that makes the printer protocol itself wait on that sign-in.

Tests show that a provider identity with no linked profile and no code is refused, that a setup code works once and only while no profile exists, and that an invite code works once and not after it ends or is withdrawn.

## Pros and Cons of the Options

### Local profiles, each linked to provider sign-ins, joined with a one-time code

- Good, because any provider can be offered safely, and Prism3D stores no name, email address or picture.
- Bad, because there are codes, profiles and linked sign-ins to build and keep.

### One configured OIDC issuer, and anyone it accepts may operate the workshop

- Good, because it matches the issuer the cluster already uses, and needs nothing else.
- Bad, because with a public provider such as Google, anyone with an account there could operate the workshop.

### An allow list of email addresses or domains for each provider

- Good, because only the people listed could sign in.
- Bad, because the deployment would hold personal information, and a list of email addresses at that.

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

[ADR 0011](0011-settings.md) records where settings are stored. Providers are deployment configuration, not a setting. Profiles, linked sign-ins and codes are the service's own data.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
