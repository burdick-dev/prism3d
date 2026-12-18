# Use one AI provider across Prism3D, with a person's own in place of the server's

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-18

## Context and Problem Statement

Reading an invoice photo ([ADR 0026](0026-spools-from-invoices.md)) needs a language model that reads images. Other features may want one later. Providers differ: hosted APIs with a key, local models at an address on the network, and some providers let an app use a person's own subscription. Who sets the provider, where is it stored, and which providers can be chosen?

## Decision Drivers

- No feature requires AI. Without a provider, each one still works, or says what a provider would add.
- No provider is built in or preferred. A local model is as much a choice as a hosted one.
- A person sets up a provider once, not once for each app.
- A key, or a subscription sign-in, never reaches the browser and is never readable by another profile.
- A subscription belongs to one person, and its plan should not be spent by others without them seeing it.
- Each setting is stored by the service that acts on it ([ADR 0011](0011-settings.md)), and the filament product can run without Prism3D ([ADR 0022](0022-filament-product.md)).

## Considered Options

- One AI provider for Prism3D: a server default, and a person's own in its place
- A provider setting in each app
- Per-person providers only
- A server provider only

## Decision Outcome

Chosen option: "One AI provider for Prism3D: a server default, and a person's own in its place", because a provider is set up once, a household or workshop can share one key or one local model, and a person can still bring their own.

**Two levels.**
- The **server default** is set in Settings → **AI provider** by a signed-in profile, under the existing workshop trust model. Every profile uses it unless they have their own.
- A **person's own provider** is set on their profile. When set, it is used for that person's requests in place of the server default. Nobody else's requests use it.
- With neither, AI features are off.

**Providers.** Anthropic, OpenAI and Google Gemini are reached through their own APIs. **OpenAI-compatible** takes an address, a model and an optional key, and covers Ollama, LM Studio, vLLM and OpenRouter. Each provider states how it can be signed in to:
- an API key;
- an address, for a model on the person's network;
- a subscription sign-in, where the provider's current terms permit an app such as Prism3D to use a person's plan. This is checked for each provider when its sign-in is built, and again when its terms change. A subscription is only ever a person's own provider, never the server default.

The person chooses the model. A feature that needs images or structured output says so, and Settings shows whether the chosen model offers it.

**Where it lives.** Bundled, `prism3d` stores the providers, as it stores profiles and sign-in. It runs the model request: a service that wants AI sends `prism3d` the request and the profile it is for, and gets the answer back. No other service reads a key or a sign-in. Standalone, the filament service runs the same code from the same library, as it does for sign-in ([ADR 0022](0022-filament-product.md)), and its settings screen shows the same AI provider section.

**Keeping keys safe.** Keys and subscription tokens are encrypted with a deployment key kept outside the database, as the project service does for storage credentials ([ADR 0011](0011-settings.md)). The browser can send a new key but never receives a saved one. A request runs with the requesting profile's provider, or the server default, and with no other.

**Addresses on the network.** An OpenAI-compatible address may be on the local network, such as `http://ollama:11434` beside the Compose stack or `http://ollama.local:11434`. It is allowed only after the person confirms that host when they save it. A confirmed private address may use plain HTTP, because a local model usually has no certificate. Any other address uses HTTPS, and Anthropic, OpenAI and Gemini always do. No request follows a redirect from HTTPS to HTTP. The server then connects to that host and no other, checks the address after DNS resolution, refuses a redirect to a different host, and caps the response size and the time, as for a self-hosted connector in [ADR 0024](0024-model-connectors.md).

**What is sent.** A feature sends the provider only what it needs, and only when it needs the model: the invoice import sends a file only when no parser reads it. Before the first request of a kind to a provider, including after the person's provider or the server default changes, the feature says which provider will receive it.

### Consequences

- Good, because AI is set up once for every app, and stays off until someone sets it up.
- Good, because a local model, a hosted key and a person's subscription are all first-class.
- Good, because keys stay in one service, encrypted, and never reach the browser or another profile.
- Bad, because this is a setting more than one service acts on, kept by one of them, an exception to [ADR 0011](0011-settings.md).
- Bad, because every AI request in a bundled install passes through `prism3d`.
- Bad, because each native provider, and each subscription sign-in, is code that follows that provider's API and terms.

### Confirmation

- Tests show a key or token never appears in an API response, and that one profile's provider is never used for another's request.
- Tests show a person's provider replaces the server default for that person only, and that a subscription cannot be saved as the server default.
- Tests show the network-address rules hold: an unconfirmed host, plain HTTP to a public address, a redirect from HTTPS to HTTP, a redirect to another host, an oversize response, and a timeout are refused.
- Provider tests run against recorded responses, not a live provider ([ADR 0005](0005-testing-trophy.md)).
- Review rejects a service other than `prism3d`, or the standalone filament service, reading a provider key, a feature that fails without a provider instead of saying what one would add, and a subscription sign-in for a provider whose terms do not permit it.

## Pros and Cons of the Options

### One AI provider for Prism3D, a server default and a person's own

- Good, because it is set up once and still lets a person bring their own.
- Bad, because it needs both a server setting and a profile setting.

### A provider setting in each app

- Good, because each service keeps its own setting, as [ADR 0011](0011-settings.md) says.
- Bad, because a person sets up the same provider and key again for each app.

### Per-person providers only

- Good, because each person pays for their own use.
- Bad, because a person without their own provider gets no AI, even where the household has one model for everyone.

### A server provider only

- Good, because there is one setting.
- Bad, because nobody can bring a subscription of their own, and one key pays for everyone.

## More Information

- [ADR 0026](0026-spools-from-invoices.md) is the first feature to use a provider.
- [ADR 0011](0011-settings.md) names the AI provider as its one shared setting.
- Providers' terms on subscription use by other apps changed several times in 2026. Check each one's own terms before building its sign-in.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
