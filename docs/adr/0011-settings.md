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
- The database, the identity providers, and object storage are deployment configuration.

## Considered Options

- One settings service that stores every key
- Each service stores the configuration it acts on, and one screen edits those APIs
- Deployment files as the only configuration, with no settings screen

## Decision Outcome

Chosen option: "Each service stores the configuration it acts on, and one screen edits those APIs", because the screen stays whole and the value stays next to the code that uses it.

`/settings` is a route of the shell. It calls each service. There is no settings process.

The printer service stores notification providers and templates, the Home Assistant connection, plugs, and printer sensors. ntfy takes a server, a topic, and an optional token. Home Assistant takes the workshop URL and token, and may name a notify service. The filament service stores drying defaults, place sensors, and the catalog snapshot settings.

The workflow stores its queue rules. The slicer stores its address. Projects stores model-site credentials. Those sections appear when the service is configured. They are not a second settings screen.

The AI providers are the exception: one setting more than one service uses. `prism3d` stores the connections and runs model requests for the others, and the standalone filament service stores its own ([ADR 0027](0027-one-ai-provider.md)).

Helm and Compose hold the database, object storage, OpenTelemetry, and the identity providers ([ADR 0004](0004-oidc-sign-in.md)). The app stores no passwords.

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
- Bad, because a signed-in person could not add a provider.

## More Information

[ADR 0004](0004-oidc-sign-in.md) records the identity providers. [ADR 0010](0010-running-services.md) records the processes.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

> The printer service stores notification providers and templates, the Home Assistant connection, plugs, and printer sensors. ntfy takes a server, a topic, and an optional token. Home Assistant takes the workshop URL and token, and may name a notify service. The filament service stores drying defaults, place sensors, and the catalog snapshot settings.

~~The printer service stores notification providers and templates, the Home Assistant connection, plugs, and printer sensors. ntfy takes a server, a topic, and an optional token. Home Assistant takes the workshop URL and token, and may name a notify service. The filament service stores drying defaults, place sensors, and the catalog snapshot settings.~~

The printer service owns the Home Assistant URL and token, printer sensor bindings, and notification configuration. The filament service owns the place climate bindings, drying defaults, and catalog snapshot settings. Settings edits each service's own bindings. The filament UI reads climate observations through the existing printer service and displays them against the bindings from the filament service. A binding names the Home Assistant address it was configured against, so values from a different address cannot fill it. The filament service does not read the Home Assistant token or contact Home Assistant in this slice.

The printer service publishes the current address and its opaque source ID in the shared database through `home_assistant_source`. The filament service checks both while saving a climate binding so a source change cannot race with validation. A switch to a different address changes the source ID, even when the operator switches back to a previously configured address. Keeping the same address while changing the token preserves the source ID. This adds neither a read of the token nor a foreign key between services.

> The database, the identity providers, and object storage are deployment configuration.
>
> Helm and Compose hold the database, object storage, OpenTelemetry, and the identity providers ([ADR 0004](0004-oidc-sign-in.md)). The app stores no passwords.

~~The database, the identity providers, and object storage are deployment configuration.~~

~~Helm and Compose hold the database, object storage, OpenTelemetry, and the identity providers ([ADR 0004](0004-oidc-sign-in.md)). The app stores no passwords.~~

The database, identity providers, and initial bundled bucket remain deployment configuration. Settings can connect an existing S3-compatible bucket for the whole workshop. The project service owns that connection and encrypts its credentials with a deployment key kept outside the database. The browser can submit replacement credentials but never receives saved credentials. This adds no store for sign-in passwords or separate administrator role: changing the connection requires a signed-in workshop profile under the existing workshop trust model.

> Settings can connect an existing S3-compatible bucket for the whole workshop.

~~Settings can connect an existing S3-compatible bucket for the whole workshop.~~

Settings manages [multiple workshop storage locations](0023-project-app.md#multiple-storage-locations) and one default for new projects. Each S3 connection retains the credential protections above. The deployment controls which dedicated filesystem roots the project service can use; Settings selects a named root, not an arbitrary server path. A location must pass an access check before use. Changing the default neither moves existing projects nor changes who may read them.
