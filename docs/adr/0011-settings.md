# Keep each setting in the service that acts on it

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

Where does workshop configuration live when more than one service acts on it?

## Decision Drivers

- Settings is one of the main screens.
- Notification providers and Home Assistant are configuration. They are not services.
- A service should not read another service's private configuration to do its own work.
- The database, the first identity provider, and object storage are deployment configuration.

## Considered Options

- One settings service that stores every key
- Each service stores the configuration it acts on, and one screen edits those APIs
- Deployment files as the only configuration, with no settings screen

## Decision Outcome

Chosen option: "Each service stores the configuration it acts on, and one screen edits those APIs", because the screen stays whole and the value stays next to the code that uses it.

`/settings` is a route of the shell. It calls each service. There is no settings process.

The printer service stores notification providers and templates, the Home Assistant connection, plugs, and printer sensors. ntfy takes a server, a topic, and an optional token. Home Assistant takes the workshop URL and token, and may name a notify service. The filament service stores drying defaults, place sensors, and the catalog snapshot settings.

The workflow stores its queue rules. The slicer stores its address. Projects stores model-site credentials. Those sections appear when the service is configured. They are not a second settings screen.

Helm and Compose hold the database, object storage, OpenTelemetry, and the first identity provider. The app stores no passwords.

### Consequences

- Good, because adding a service adds a section instead of a new settings application.
- Good, because a notification is sent by the service that already saw the job.
- Bad, because the settings screen depends on more than one API.
- Bad, because a secret used by a service lives in that service's store.

### Confirmation

Review rejects a settings process, a notify process, and a deployment value such as the database URL edited as a workshop setting.

## Pros and Cons of the Options

### One settings service that stores every key

- Good, because one store would back the whole screen.
- Bad, because every service would read a shared key space, including secrets it does not use.

### Each service stores the configuration it acts on, and one screen edits those APIs

- Good, because the printer service can send to ntfy without asking another process for the topic.
- Bad, because the screen assembles itself from several APIs.

### Deployment files as the only configuration, with no settings screen

- Good, because the operator would change a file and restart.
- Bad, because PrintBuddy's settings experience would have no equivalent, and a signed-in person could not add a provider.

## More Information

[ADR 0004](0004-oidc-sign-in.md) records the identity providers. [ADR 0010](0010-running-services.md) records the processes.

## Amendments

~~None.~~

### Amendment 1

- Date: 2026-12-06

This sentence is struck:

~~Bad, because PrintBuddy's settings experience would have no equivalent, and a signed-in person could not add a provider.~~

Bad, because a signed-in person could not add a provider. Whether someone runs another workshop program has no bearing on this.
