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
- The deployment provides databases, identity providers and allowed filesystem roots. Storage manages locations within those limits.

## Considered Options

- One settings service that stores every key
- Each service stores the configuration it acts on, and one screen edits those APIs
- Deployment files as the only configuration, with no settings screen

## Decision Outcome

Chosen option: "Each service stores the configuration it acts on, and one screen edits those APIs", because the screen stays whole and the value stays next to the code that uses it.

`/settings` is the Settings app, which every release includes ([ADR 0010](0010-running-services.md)). It has screens only. It owns the common sections and shows the sections each installed app contributes, and it calls each service. There is no settings process.

The Settings screens are one way to change configuration, not where it lives. An app's configuration, and what it needs in order to run, belong to the service that acts on them. An app works when the Settings screens are absent.

The printer service stores notification providers and templates. ntfy takes a server, a topic, and an optional token. Home Assistant may name a notify service. The filament service stores drying defaults, place sensors, and the catalog snapshot settings.

The workflow stores its queue rules. The slicer stores its address. Projects stores model-site credentials. Those sections appear when the service is configured. They are not a second settings screen.

When several areas need the same connection, the host runs the shared implementation. For example, the host runs model requests in every release ([ADR 0027](0027-one-ai-provider.md)). One settings screen does not give another service access to a credential.

The deployment configures the databases and [identity providers](0004-oidc-sign-in.md). The app stores no sign-in passwords.

The deployment configures optional [OpenTelemetry export](0001-runtime-baseline.md#operational-telemetry), not the external observability platform itself. Workshop users do not need an observability account or connection to configure a device or automation.

### Managed storage

[Storage](0029-managed-storage.md) owns named destinations, credentials, quotas and location health. Only an Admin may register, probe or change a shared location. Settings offers deployment-approved roots, not arbitrary paths, and never returns saved credentials. Storage encrypts S3 credentials with a deployment key kept outside its database.

The consuming module owns the choice of location for its records. For example, Projects can offer writers an authorized destination picker without exposing connection settings. Changing the default for new projects does not move old ones or change where Observations writes archives.

Settings lets an Admin define reusable [storage policies](0029-managed-storage.md#automatic-storage-tiering) with primary and archival locations, age or capacity triggers and warning thresholds. Show which content would move before applying a rule to existing data. Report blocked transfers and low space without changing the owning module's retention rules.

### Device providers

Home Assistant is the first device provider, not a platform dependency. Today storage climate, automatic dryer monitoring and external printer outlets use its integration. The target is for a module to request a capability, such as temperature, humidity, power in watts, cumulative energy in kWh or a controllable switch. A power meter does not imply a switch.

[Milestone 1](https://github.com/burdick-dev/prism3d/issues/585) includes Home Assistant, direct Tasmota over HTTP, generic MQTT, native ESPHome, Matter and HomeKit providers. Only the MQTT integration needs access to the user's external MQTT broker. It is not the transport for Prism3D's own rules.

The provider handles discovery, credentials, protocol details and reconnects. The consuming module owns the binding and behavior. Identify the source, device and capability independently of display names. Carry the source generation, binding revision, observation time, availability and units with readings. Reject stale bindings and readings from a replaced source. Never silently switch providers when a device disappears or appears through two integrations.

[Observations](0013-sampled-readings.md#capture-policy) owns measurement series, capture profiles and retention policies. Settings lets an Admin set workshop defaults, assign a reusable profile to multiple devices and override individual device or series settings. Before applying a shared change, show which devices and automations it affects and which overrides remain in force. Binding the same capability to another resource does not create a second series or grant access to unrelated history.

With no provider configured, do not make provider requests. With a bound provider offline, mark its observations unavailable rather than substituting zero. Only the dependent behavior is affected. A rule triggered by a machine job, for example, needs no external sensor. Connecting an optional integration must not require configuring Prism3D's internal event routing.

### Home Assistant connection and device bindings

When Home Assistant provides devices, the host owns one shared connection per installation ([ADR 0010](0010-running-services.md)). Until the host is split out ([#566](https://github.com/burdick-dev/prism3d/issues/566)), `prism3d` holds it in the workshop and `filament-service` in [standalone Filament](0022-filament-product.md). Share discovery, subscriptions, health checks and reconnect logic. On Compose and Helm, General settings can connect to Home Assistant but do not require it. In a Home Assistant App, use the [Supervisor Core proxy](https://developers.home-assistant.io/docs/apps/communication/) and show connection status without asking for a URL or token. The Supervisor credential has administrative authority; keep it on the server, separate from [human identity](0004-oidc-sign-in.md#home-assistant-apps).

The service using a device owns the binding. The printer service owns printer sensors and plugs. Filament owns place climate, dryer meters and drying defaults. Only an Admin may discover devices or change shared bindings. A viewer may read only observations bound to visible resources. Expose neither an arbitrary entity lookup nor a generic Home Assistant command to viewers. A background dryer monitor needs no open browser or human session.

Reuse the same settings sections in each host, preserving browser, profile and installation scope. General includes connection status and personal appearance; Filament includes inventory preferences, invoice model, API clients and Spoolman access as permitted. Keep individual bindings with the relevant device or place. Omit sections that do not apply rather than maintaining a second settings implementation.

### Consequences

- Good, because adding a service adds a section instead of a new settings application.
- Good, because a notification is sent by the service that already saw the job.
- Bad, because the settings screen depends on more than one API.
- Bad, because a secret used by a service lives in that service's store.

### Confirmation

Review rejects a settings process, a notify process, and a deployment value such as the database URL edited as a workshop setting.

Test the device contract without Home Assistant. Run the same recorded readings and outages through a provider stand-in and the Home Assistant adapter with fixtures. Require the same dryer history and verify that a read-only meter cannot offer a power command. Test ingress identity separately; a failed sensor provider must never relax access checks.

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

The target is the rule [above](#home-assistant-connection-and-device-bindings): the host owns the shared Home Assistant connection and its credentials, and each service owns the bindings for the devices it uses. The printer service keeps printer sensor bindings and notification configuration. Today, before the host is split out ([#566](https://github.com/burdick-dev/prism3d/issues/566)), the `prism3d` server hosts the shared connection in the bundle, so the program that holds the printer service also holds the Home Assistant URL and token. Filament owns place climate bindings, drying defaults and catalog snapshot settings. Bundled Filament consumes the host's readings without reading its token. Standalone Filament uses the [same connection rules](#home-assistant-connection-and-device-bindings) locally.

Today the printer service in the bundle publishes the current address and its opaque source ID in the shared database through `home_assistant_source`. Once each app has its own database, the validation below can no longer run in the same transaction as the source. The proposal is that the host publishes the current source id with a revision in its contract. A service saves a binding with the source id and revision it checked, on condition that the revision is still current, and refuses readings from any other source. The host's change stream only prompts a service to check again; it does not stand in for that conditional save ([ADR 0010](0010-running-services.md#what-535-537-and-569-implement)). [#535](https://github.com/burdick-dev/prism3d/issues/535) defines that contract. The rules below hold whatever carries it. Standalone Filament must not need this workshop view. In either host, validate the source while saving a binding so a change cannot race with validation. Reject readings from a different source. A switch to a different address changes the source ID, even when the operator switches back to a previously configured address. Keeping the same address while changing the token preserves the source ID. This adds neither a read of another service's token nor a foreign key between services.

> The database, the identity providers, and object storage are deployment configuration.
>
> Helm and Compose hold the database, object storage, OpenTelemetry, and the identity providers ([ADR 0004](0004-oidc-sign-in.md)). The app stores no passwords.

~~The database, the identity providers, and object storage are deployment configuration.~~

~~Helm and Compose hold the database, object storage, OpenTelemetry, and the identity providers ([ADR 0004](0004-oidc-sign-in.md)). The app stores no passwords.~~

The current alpha provisions a bundled bucket and stores connections in Projects. The [managed storage rule](#managed-storage) moves connection management to Storage while preserving credential protection and the [workshop administration boundary](../development/workshop-permissions.md).

> Settings can connect an existing S3-compatible bucket for the whole workshop.

~~Settings can connect an existing S3-compatible bucket for the whole workshop.~~

Settings edits [multiple workshop storage locations](0029-managed-storage.md#locations-and-access) through Storage and the [default for new projects](0023-project-app.md#multiple-storage-locations) through Projects. A location must pass an access check before use. Changing the default neither moves existing projects nor changes who may read them.
