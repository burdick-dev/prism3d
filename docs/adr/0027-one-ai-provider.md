# Keep AI accounts personal and share credential-free local models

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-20

## Context and Problem Statement

Reading an invoice photo ([ADR 0026](0026-spools-from-invoices.md)) needs a language model that reads images. Other features may want one later. Providers differ: hosted APIs with a key, local models at an address on the network, and some providers let an app use a person's own subscription. A household or workshop may use more than one: a hosted provider and a local model, say. Who connects a provider, where is it stored, which providers can be connected, and who chooses the model?

## Decision Drivers

- No feature requires AI. Without a provider, each one still works, or says what a provider would add.
- No provider is built in or preferred. A local model is as much a choice as a hosted one.
- A person connects an account once across apps. Nobody else should spend that person's credits or use their subscription.
- A household can run a local model for everyone without each person configuring the same server.
- A saved key, or a subscription sign-in, is never sent back to the browser.
- Prism3D serves one person or one household, not a community workshop. Sharing rules fit that, and are revisited if makers' communities take it up.
- Which model a feature uses is a person's preference.
- Each setting is stored by the service that acts on it ([ADR 0011](0011-settings.md)), and the filament product can run without Prism3D ([ADR 0022](0022-filament-product.md)).

## Considered Options

- Personal connections, shared credential-free local providers and personal model choices
- Connections for the whole server, and each person's choice of model
- One AI provider for Prism3D: a server default, and a person's own in its place
- A provider setting in each app
- Per-person providers only

## Decision Outcome

Chosen option: **personal connections, shared credential-free local providers and personal model choices**. A hobbyist's household shares the workshop and its saved work, not personal entitlements. The previous server-wide decision for hosted accounts and keys is superseded. No admin roles, per-person permission lists or sharing switches are needed.

The same boundary applies outside AI: local printers and bundled SearXNG are workshop resources. Manufacturer accounts, community accounts and hosted search keys are personal. A cloud-only printer requires that person's own verified access. Saving work to a shared resource does not share the connection that produced it.

**Connections.** Settings → **General** → **AI providers** distinguishes **Your profile** from **Workshop**:

| Scope | Connections | Who can see, use and manage them |
| --- | --- | --- |
| Your profile | Hosted providers, API keys, subscriptions and any credentialed endpoint, including a local one | Only the signed-in profile that connected it |
| Workshop | A deliberately configured, confirmed local service that requires no credentials, such as a household Ollama server | Any signed-in profile |

A missing key alone does not make a service shared. A hosted endpoint without a key is still personal. Recheck locality when connecting; never send a workshop request to a public address. Adding a credential or changing an address must not silently change the audience of a connection. Create a separate connection when the scope changes.

Each provider kind at an address is unique **within its scope and owner**, not across the installation. Two people can independently connect the same provider without learning about each other. A connection's kind is fixed. A new address drops its key. Verify a new or replacement connection before saving it: check the model list without retaining the response, or complete the permitted provider sign-in. A failed replacement leaves the working connection intact.

**Models.** A connection holds no model. Each person chooses from their own providers and shared local services. Settings → **Filament** holds a preferred invoice model and an optional, different backup. Clearing the preferred model promotes the backup. A choice belongs to the connection it was chosen on. Removing that connection, or moving it to another address, removes every choice on it; a remaining backup becomes the preferred model. Connecting the same provider again brings nothing back. Never substitute another profile's connection or silently switch between a personal and a workshop endpoint at the same address.

Prism3D does not rank the listed models by capability. If the preferred model fails, use only that person's configured, still-authorized backup and report which model ran and why. With no usable model, explain what is missing, link to setup and offer the non-AI path. For example, vendor parsers and manual entry still work. A reviewed purchase saved to the shared inventory is visible under the inventory's usual rules. Seeing that purchase does not authorize anyone to run another extraction with the original person's key.

**Providers.** Anthropic, OpenAI, Google Gemini and xAI are reached through their own APIs. **OpenAI-compatible** takes an address and an optional key, and covers Ollama, LM Studio, vLLM and OpenRouter. Each provider states how it can be connected:
- an API key;
- an address, for a model on the network;
- a personal subscription sign-in, where the provider's current terms permit an app such as Prism3D to use that person's plan. Check each provider when building its sign-in and again when its terms change. Only the initiating profile may complete the sign-in.

**ChatGPT.** ChatGPT is the one subscription connected for now. It is a kind of its own beside the OpenAI API key, and both can be connected. It uses OpenAI's open-source Sign in with ChatGPT route, which is for apps a person runs on their own machines; Prism3D is self-hosted, so it qualifies. Signing in opens ChatGPT in a new tab. After the person approves Prism3D, ChatGPT sends the browser to `http://127.0.0.1:1455/auth/callback`, the only address the route allows. That page doesn't load, because Prism3D runs on a server, so the person pastes its address back into Prism3D. The server keeps each started sign-in (its state, PKCE verifier and nonce) for ten minutes and uses it once. It redeems the code, checks the ID token against OpenAI's keys and the nonce, checks that the plan grants `chatgpt.tokens.use.direct`, and asks the plan for its models before saving anything. The sign-in is sealed like a key. Prism3D refreshes the access token before it expires, one request at a time, and asks the person to sign in again once ChatGPT no longer accepts it. Signing in again replaces the saved sign-in only once the new one completes. The server keeps the host id it names to OpenAI and the client id OpenAI issues at its first sign-in. Removing ChatGPT deletes the saved sign-in and then revokes it at OpenAI; a revocation that fails is logged and does not keep the connection.

The installation's host and client IDs do not identify an owner. Completion, replacement, refresh and revocation apply only to the initiating profile's ChatGPT connection. A previous workshop-wide sign-in is cleared with the other earlier connections.

**Where it lives.** The host stores the connections, as it stores profiles and sign-in ([ADR 0010](0010-running-services.md)). Until the host is split out ([#566](https://github.com/burdick-dev/prism3d/issues/566)), that is the `prism3d` server in the bundle. The host runs the model request: a service that wants AI sends the host the request and the profile it is for, and gets the answer back. Where the person's page already holds what the model reads, as the invoice import holds the file, the page carries the request: it sends the file to the host, which runs it for the session's profile, and takes the answer to the service that wanted it. No internal route between the services is needed. No other service reads a key or a sign-in. In Filament by Prism3D the host does the same, and the Settings app shows the same AI providers section ([ADR 0022](0022-filament-product.md)). Until the host is split out, the standalone filament service runs that code from the same library, as it does for sign-in.

**Enforcement.** Use the trusted session profile, never an owner supplied in the request body. Check access on the server for lists, status, model discovery, tests, edits, removal and every execution, including retries and backups. Do not reveal another person's connection names, models, usage, errors or existence through direct IDs, duplicate checks, caches or events. An open workshop does not give a guest access to providers. Removing a profile removes its credentials, pending sign-ins and preferences, not shared local services, other profiles' connections or saved workshop work.

**Keeping keys safe.** Keys and subscription tokens are encrypted with a deployment key kept outside the database, as the project service does for storage credentials ([ADR 0011](0011-settings.md)), and bound to the owning profile and connection. The browser can send a new key but never receives a saved one or a token.

**Earlier shared connections.** No deployment kept connections worth carrying over, so the change clears the earlier server-wide connections, the sign-ins started for them and the model choices made from them. Nobody inherits a legacy credential, and each person connects their own. Saved purchases and projects are untouched.

**Addresses on the network.** An OpenAI-compatible address may be on the local network, such as `http://ollama:11434` beside the Compose stack or `http://ollama.local:11434`. It is allowed only after the person confirms that host when they save it. A confirmed private address may use plain HTTP, because a local model usually has no certificate. Any other address uses HTTPS, and Anthropic, OpenAI, Gemini and xAI always do. No request follows a redirect from HTTPS to HTTP. The server then connects to that host and no other, checks the address after DNS resolution (plain HTTP goes only to private addresses, so a confirmed name that resolves to a public one is not contacted), refuses a redirect to a different host, and caps the response size and the time, as for a self-hosted connector in [ADR 0024](0024-model-connectors.md).

**What is sent.** A feature sends the provider only what it needs, and only when it needs the model: the invoice import sends a file only when no parser reads it. Where a person hands a feature something it may send, the screen always says so in plain text: the invoice import's file picker says that photos and documents no parser reads are read with AI, using the models the person chose in Settings. It names no provider or model and asks for no confirmation; choosing the file is the consent.

### Consequences

- Good, because each person sets up a provider once across apps and can use household infrastructure without sharing a paid account.
- Good, because a local model, a hosted key and a person's subscription are all first-class, and can be connected side by side.
- Good, because each person chooses their own model without touching anyone else's.
- Good, because keys stay in one service, encrypted, and never reach the browser.
- Bad, because each person connects and pays for their own hosted providers.
- Bad, because a model that cannot do what a feature asks is found out only when the feature tries it.
- Bad, because this is a setting more than one service acts on, kept by one of them, an exception to [ADR 0011](0011-settings.md).
- Bad, because every AI request passes through the host.
- Bad, because each native provider, and each subscription sign-in, is code that follows that provider's API and terms.

### Confirmation

- Tests with two profiles and a guest show that only the owner can list, test, change, remove or spend a personal connection. A forged ID, switched session or failed preferred model cannot reach another person's provider. A sealed key cannot be moved to another profile or connection.
- Tests show both profiles can choose a confirmed credential-free local service independently. A keyless public URL and a credentialed local service are not workshop providers. Removing one profile preserves the other person's choices and shared work.
- Tests show the network-address rules hold: an unconfirmed host, plain HTTP to a public address, plain HTTP to a confirmed name that resolves to a public address, a redirect from HTTPS to HTTP, a redirect to another host, an oversize response, and a timeout are refused.
- Provider tests run against recorded responses, not a live provider ([ADR 0005](0005-testing-trophy.md)).
- Review rejects a service other than the host reading a provider key or token (until the host is split out, `prism3d` and the standalone filament service stand in for it), a feature that fails without a provider instead of saying what one would add, and a subscription sign-in for a provider whose terms do not permit it.

## Pros and Cons of the Options

### Personal connections, shared credential-free local providers and personal model choices

- Good, because billing and provider access follow the person while a local model is set up once for the home.
- Bad, because model lookup, execution and migration must distinguish two scopes.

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
- [ADR 0011](0011-settings.md) assigns AI requests to one service across apps. Central storage does not make credentials shared.
- [ADR 0024](0024-model-connectors.md) applies the same personal credential boundary to model sites. [#55](https://github.com/burdick-dev/prism3d/issues/55) and [#426](https://github.com/burdick-dev/prism3d/issues/426) cover cloud printers and community accounts.
- Providers' terms on subscription use by other apps changed several times in 2026. Check each one's own terms before building its sign-in.
- [Sign in with ChatGPT for open-source apps](https://developers.openai.com/siwc/token-sharing-open-source) describes the ChatGPT route.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
