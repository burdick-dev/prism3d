# Connect AI providers once for Prism3D, and let each person choose the models

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-19

## Context and Problem Statement

Reading an invoice photo ([ADR 0026](0026-spools-from-invoices.md)) needs a language model that reads images. Other features may want one later. Providers differ: hosted APIs with a key, local models at an address on the network, and some providers let an app use a person's own subscription. A household or workshop may use more than one: a hosted provider and a local model, say. Who connects a provider, where is it stored, which providers can be connected, and who chooses the model?

## Decision Drivers

- No feature requires AI. Without a provider, each one still works, or says what a provider would add.
- No provider is built in or preferred. A local model is as much a choice as a hosted one.
- A provider is connected once, not once for each app or each person.
- A key, or a subscription sign-in, never reaches the browser.
- A subscription belongs to one person, and its plan should not be spent by others without them seeing it.
- Which model a feature uses is a person's preference.
- Each setting is stored by the service that acts on it ([ADR 0011](0011-settings.md)), and the filament product can run without Prism3D ([ADR 0022](0022-filament-product.md)).

## Considered Options

- Connections for the whole server, and each person's choice of model
- One AI provider for Prism3D: a server default, and a person's own in its place
- A provider setting in each app
- Per-person providers only

## Decision Outcome

Chosen option: "Connections for the whole server, and each person's choice of model", because a provider is connected once for everyone, a household can connect a hosted provider and a local model side by side, and each person still picks the model that suits them.

**Connections.** Settings → **AI providers** lists the server's connected providers, as many as are needed. Any signed-in profile connects, changes or removes one, under the existing workshop trust model. Every profile uses them. Each kind of provider at one address is connected once. With none, AI features are off.

**Models.** A connection holds no model. Each person chooses, for each feature, a model from those the connected providers list: for reading an invoice, a preferred model and an optional backup, which may come from different providers. A person's choices are their own, and no other profile's requests use them. Prism3D does not sort the listed models by what they can do. When a model cannot do what a feature asks, such as reading a photo, the feature says so and the person chooses another.

**Providers.** Anthropic, OpenAI and Google Gemini are reached through their own APIs, with an API key. **OpenAI-compatible** takes an address and an optional key, and covers Ollama, LM Studio, vLLM and OpenRouter. A subscription sign-in is not offered: a connection serves every profile, and a subscription is one person's plan.

**Where it lives.** Bundled, `prism3d` stores the connections, as it stores profiles and sign-in. It runs the model request: a service that wants AI sends `prism3d` the request and the profile it is for, and gets the answer back. No other service reads a key. Standalone, the filament service runs the same code from the same library, as it does for sign-in ([ADR 0022](0022-filament-product.md)), and its settings screen shows the same AI providers section.

**Keeping keys safe.** Keys are encrypted with a deployment key kept outside the database, as the project service does for storage credentials ([ADR 0011](0011-settings.md)), and bound to the connection they were saved for. The browser can send a new key but never receives a saved one.

**Addresses on the network.** An OpenAI-compatible address may be on the local network, such as `http://ollama:11434` beside the Compose stack or `http://ollama.local:11434`. It is allowed only after the person confirms that host when they save it. A confirmed private address may use plain HTTP, because a local model usually has no certificate. Any other address uses HTTPS, and Anthropic, OpenAI and Gemini always do. No request follows a redirect from HTTPS to HTTP. The server then connects to that host and no other, checks the address after DNS resolution, refuses a redirect to a different host, and caps the response size and the time, as for a self-hosted connector in [ADR 0024](0024-model-connectors.md).

**What is sent.** A feature sends the provider only what it needs, and only when it needs the model: the invoice import sends a file only when no parser reads it. Before the first request of a kind to a provider, including after the person's choice of model changes, the feature says which provider will receive it.

### Consequences

- Good, because AI is set up once for every app and every person, and stays off until someone sets it up.
- Good, because a local model and a hosted key are both first-class, and can be connected side by side.
- Good, because each person chooses their own model without touching anyone else's.
- Good, because keys stay in one service, encrypted, and never reach the browser.
- Bad, because every profile spends the connected providers' keys; nobody can bring a key or a subscription of their own.
- Bad, because a model that cannot do what a feature asks is found out only when the feature tries it.
- Bad, because this is a setting more than one service acts on, kept by one of them, an exception to [ADR 0011](0011-settings.md).
- Bad, because every AI request in a bundled install passes through `prism3d`.
- Bad, because each native provider is code that follows that provider's API.

### Confirmation

- Tests show a key never appears in an API response, and that a key saved for one connection does not open for another.
- Tests show one person's choice of model is never used for another person's request.
- Tests show the network-address rules hold: an unconfirmed host, plain HTTP to a public address, a redirect from HTTPS to HTTP, a redirect to another host, an oversize response, and a timeout are refused.
- Provider tests run against recorded responses, not a live provider ([ADR 0005](0005-testing-trophy.md)).
- Review rejects a service other than `prism3d`, or the standalone filament service, reading a provider key, and a feature that fails without a provider instead of saying what one would add.

## Pros and Cons of the Options

### Connections for the whole server, and each person's choice of model

- Good, because a provider is connected once, and several can be.
- Good, because the model, which people disagree on, is each person's own.
- Bad, because nobody can bring their own key or subscription.

### One AI provider for Prism3D, a server default and a person's own

- Good, because it is set up once and still lets a person bring their own.
- Bad, because a household cannot connect a hosted provider and a local model side by side.
- Bad, because the model is tied to the provider, so choosing another model means changing the provider for everyone.

### A provider setting in each app

- Good, because each service keeps its own setting, as [ADR 0011](0011-settings.md) says.
- Bad, because the same provider and key are set up again for each app.

### Per-person providers only

- Good, because each person pays for their own use.
- Bad, because a person without their own provider gets no AI, even where the household has one model for everyone.

## More Information

- [ADR 0026](0026-spools-from-invoices.md) is the first feature to use a provider.
- [ADR 0011](0011-settings.md) names the AI provider as its one shared setting.
- Providers' terms on subscription use by other apps changed several times in 2026. Check each one's own terms before offering a subscription sign-in, which would also need connections of a person's own.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
