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
- A saved key, or a subscription sign-in, is never sent back to the browser.
- Prism3D serves one person or one household, not a community workshop. Sharing rules fit that, and are revisited if makers' communities take it up.
- Which model a feature uses is a person's preference.
- Each setting is stored by the service that acts on it ([ADR 0011](0011-settings.md)), and the filament product can run without Prism3D ([ADR 0022](0022-filament-product.md)).

## Considered Options

- Connections for the whole server, and each person's choice of model
- One AI provider for Prism3D: a server default, and a person's own in its place
- A provider setting in each app
- Per-person providers only

## Decision Outcome

Chosen option: "Connections for the whole server, and each person's choice of model", because a provider is connected once for everyone, a household can connect a hosted provider and a local model side by side, and each person still picks the model that suits them.

**Connections.** Settings → **General** lists the workshop's connected providers, as many as are needed. Any signed-in profile connects, changes or removes one; there is no admin role yet. Every profile uses them. Each kind of provider at one address is connected once, and its kind is fixed when it is connected. Changing a connection replaces what was saved with it: a new address drops its key. A connection is saved only once the provider answers with it. For a key, Prism3D asks the provider for its list of models, the request Open WebUI's Verify Connection makes, and keeps nothing from the answer. For a subscription, the sign-in must complete. With none, AI features are off.

**Models.** A connection holds no model. Each person chooses, for each feature, a model from those the connected providers list. For reading an invoice, Settings → **Filament** holds a preferred model and an optional backup, which may come from different providers. These are the person's own settings, not the workshop's, and no other profile's requests use them. Prism3D does not sort the listed models by what they can do. When a model cannot do what a feature asks, such as reading a photo, the feature says so and the person chooses another. The backup is used automatically whenever the preferred model fails, and the result says which model read it and why. A backup needs a preferred model and must be a different model; clearing the preferred model makes the backup the preferred one. A choice is kept by the provider's kind and address, not by its connection: while that provider is not connected the choice stays, marked unavailable, and it returns when the same provider is connected again.

**Providers.** Anthropic, OpenAI, Google Gemini and xAI are reached through their own APIs. **OpenAI-compatible** takes an address and an optional key, and covers Ollama, LM Studio, vLLM and OpenRouter. Each provider states how it can be connected:
- an API key;
- an address, for a model on the network;
- a subscription sign-in, where the provider's current terms permit an app such as Prism3D to use a person's plan. This is checked for each provider when its sign-in is built, and again when its terms change. A subscription is connected for the workshop like any other provider: every profile's requests may spend that person's plan.

**ChatGPT.** ChatGPT is the one subscription connected for now. It is a kind of its own beside the OpenAI API key, and both can be connected. It uses OpenAI's open-source Sign in with ChatGPT route, which is for apps a person runs on their own machines; Prism3D is self-hosted, so it qualifies. Signing in opens ChatGPT in a new tab. After the person approves Prism3D, ChatGPT sends the browser to `http://127.0.0.1:1455/auth/callback`, the only address the route allows. That page doesn't load, because Prism3D runs on a server, so the person pastes its address back into Prism3D. The server keeps each started sign-in (its state, PKCE verifier and nonce) for ten minutes and uses it once. It redeems the code, checks the ID token against OpenAI's keys and the nonce, checks that the plan grants `chatgpt.tokens.use.direct`, and asks the plan for its models before saving anything. The sign-in is sealed like a key. Prism3D refreshes the access token before it expires, one request at a time, and asks the person to sign in again once ChatGPT no longer accepts it. Signing in again replaces the saved sign-in only once the new one completes. The server keeps the host id it names to OpenAI and the client id OpenAI issues at its first sign-in. Removing ChatGPT deletes the saved sign-in and then revokes it at OpenAI; a revocation that fails is logged and does not keep the connection.

**Where it lives.** Bundled, `prism3d` stores the connections, as it stores profiles and sign-in. It runs the model request: a service that wants AI sends `prism3d` the request and the profile it is for, and gets the answer back. No other service reads a key or a sign-in. Standalone, the filament service runs the same code from the same library, as it does for sign-in ([ADR 0022](0022-filament-product.md)), and its settings screen shows the same AI providers section.

**Keeping keys safe.** Keys and subscription tokens are encrypted with a deployment key kept outside the database, as the project service does for storage credentials ([ADR 0011](0011-settings.md)), and bound to the connection they were saved for. The browser can send a new key but never receives a saved one or a token.

**Addresses on the network.** An OpenAI-compatible address may be on the local network, such as `http://ollama:11434` beside the Compose stack or `http://ollama.local:11434`. It is allowed only after the person confirms that host when they save it. A confirmed private address may use plain HTTP, because a local model usually has no certificate. Any other address uses HTTPS, and Anthropic, OpenAI, Gemini and xAI always do. No request follows a redirect from HTTPS to HTTP. The server then connects to that host and no other, checks the address after DNS resolution (plain HTTP goes only to private addresses, so a confirmed name that resolves to a public one is not contacted), refuses a redirect to a different host, and caps the response size and the time, as for a self-hosted connector in [ADR 0024](0024-model-connectors.md).

**What is sent.** A feature sends the provider only what it needs, and only when it needs the model: the invoice import sends a file only when no parser reads it. Before the first request of a kind to a provider, including after the person's choice of model changes, the feature says which provider will receive it.

### Consequences

- Good, because AI is set up once for every app and every person, and stays off until someone sets it up.
- Good, because a local model, a hosted key and a person's subscription are all first-class, and can be connected side by side.
- Good, because each person chooses their own model without touching anyone else's.
- Good, because keys stay in one service, encrypted, and never reach the browser.
- Bad, because every profile spends the connected providers' keys and plans, a subscription included; nobody keeps a connection of their own.
- Bad, because a model that cannot do what a feature asks is found out only when the feature tries it.
- Bad, because this is a setting more than one service acts on, kept by one of them, an exception to [ADR 0011](0011-settings.md).
- Bad, because every AI request in a bundled install passes through `prism3d`.
- Bad, because each native provider, and each subscription sign-in, is code that follows that provider's API and terms.

### Confirmation

- Tests show a key or token never appears in an API response, and that a key saved for one connection does not open for another.
- Tests show one person's choice of model is never used for another person's request.
- Tests show the network-address rules hold: an unconfirmed host, plain HTTP to a public address, plain HTTP to a confirmed name that resolves to a public address, a redirect from HTTPS to HTTP, a redirect to another host, an oversize response, and a timeout are refused.
- Provider tests run against recorded responses, not a live provider ([ADR 0005](0005-testing-trophy.md)).
- Review rejects a service other than `prism3d`, or the standalone filament service, reading a provider key or token, a feature that fails without a provider instead of saying what one would add, and a subscription sign-in for a provider whose terms do not permit it.

## Pros and Cons of the Options

### Connections for the whole server, and each person's choice of model

- Good, because a provider is connected once, and several can be.
- Good, because the model, which people disagree on, is each person's own.
- Bad, because a subscription connected for the workshop is spent by everyone in it.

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
- Providers' terms on subscription use by other apps changed several times in 2026. Check each one's own terms before building its sign-in.
- [Sign in with ChatGPT for open-source apps](https://developers.openai.com/siwc/token-sharing-open-source) describes the ChatGPT route.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
