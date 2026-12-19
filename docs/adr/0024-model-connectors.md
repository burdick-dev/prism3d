# Browse and import models through per-person connectors

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-15

## Context and Problem Statement

People find models on MakerWorld, Printables, Thingiverse and Manyfold. How does Prism3D let a person browse those sites and keep a model, with attribution, without leaving the app?

## Decision Drivers

- A person browses inside the app, and a download goes into app storage, not the computer's downloads folder.
- Sites send headers that stop their pages being embedded, and [ADR 0008](0008-frontend-composition.md) rejects iframes.
- Some sources need a signed-in account, and an account belongs to a person.
- Each import keeps its origin ([ADR 0023](0023-project-app.md)).
- Sites differ in what they permit automated clients to do.

## Considered Options

- A browse screen of our own, backed by server-side connectors
- Paste a link only
- A browser extension that sends the page you are viewing

## Decision Outcome

Chosen option: "A browse screen of our own, backed by server-side connectors", because the person stays in the app and the file arrives with its origin.

- A **connector** is a module in the `project-service`. It can search, read a model's details, and, only where the source permits it, fetch a file. A source with search and details but no fetch shows its results with an Open on site action, and the file arrives by the extension or by upload. A connector is not its own service ([ADR 0010](0010-running-services.md)).
- The browse screen draws the results itself: thumbnail, title, author, license. "Add to project" has the server fetch the file into storage and record the origin: the model's URL, the author, the license, and the connector.
- A **connection** belongs to one profile. The credential is stored encrypted, is read only for that profile's requests, and never reaches the browser. A source that allows anonymous use works with no connection.
- A source whose terms bar automated access, MakerWorld's Terms of Use for one, gets no connector and no server fetch of its pages, metadata or thumbnails. A person browses it in their own browser. A browser extension sends the file they download with the site's own button, and the page's URL, to the project. Pasting a link and uploading the file by hand always work, with the origin recorded from what the person gives.
- **Paste a link** to a source that permits it is fetched by the server. The server fetch of a pasted link allows only `http` and `https`. It refuses loopback, private and link-local addresses after DNS resolution, connects to the address it checked, and checks again after each redirect. It refuses a redirect to a different host, and it caps the response size and the time. Connectors for a fixed site use fixed hosts and are not subject to these paste rules. A connector for a self-hosted source, such as a Manyfold instance, uses an address the person gives, which is usually on the local network. Private addresses are allowed for it only after the person confirms that host when they save the connection. The server then connects to that host and no other, checks the address after DNS resolution, refuses a redirect to a different host, and caps the response size and the time.
- A connector offers only what its site permits. A site with no supported way to search or download is listed as unsupported, not scraped around.
- Imports store the license text or link with the revision, and the app shows it.

### Consequences

- Good, because one consistent screen covers every source.
- Good, because the server records who imported what, under which account.
- Bad, because each connector is code that follows a site's changes.
- Bad, because a site that forbids automated access gets no connector, and people use the extension, "paste a link" or add the file by hand with an origin they enter.
- Bad, because the sources checked so far (Manyfold, MyMiniFactory, Thingiverse) are not all confirmed to permit what a connector does, and their terms are not all read.

### Confirmation

- A connector's tests run against recorded responses and a disposable fixture, not a live site ([ADR 0005](0005-testing-trophy.md)).
- A test shows a connection's credential never appears in an API response.
- A test shows a saved instance address reaches only its confirmed host, and that a redirect elsewhere is refused.
- Tests show each paste-fetch refusal holds: a scheme other than `http` or `https`, a loopback, private or link-local address, a redirect to such an address, a redirect to a different host, an oversize response, and a timeout.
- Review rejects an embedded site page, a connector that is its own process, a stored credential readable by another profile, and an import without an origin, and a fetch of a user-supplied URL that skips these checks.

## Pros and Cons of the Options

### A browse screen of our own, backed by server-side connectors

- Good, because it is consistent and stays in the app.
- Bad, because the connectors need upkeep.

### Paste a link only

- Good, because it is cheap and works for any parseable page.
- Bad, because the person leaves the app to browse.

### A browser extension that sends the page you are viewing

- Good, because the person uses the real site with their own login.
- Bad, because it is a second product to build and ship, and it works only where installed.

## More Information

- Manyfold is a source: a person can import a project from their instance, or their whole library, keeping each model's license, creator and a link back. The project app does what a model library does for the workflow, so a person has no reason to keep both, as with the filament app and Spoolman.
- The sources and what is known of each are in the issue for the first connectors (#33). Read each site's own terms before building a connector for it.
- Which sites get a connector first is a question for the issue, and depends on each site's published API and terms. Check them before the issue promises one.
- #33 holds the project and the first connectors.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

~~None.~~

### User-initiated file handoff

> A browser extension sends the file they download with the site's own button, and the page's URL, to the project.

~~A browser extension sends the file they download with the site's own button, and the page's URL, to the project.~~

The first handoff needs only a browser. Discover keeps the chosen listing in a [Projects dialog](../design/projects.md#first-drop-one-3mf-from-discover) and opens the original site separately. The person uses the site's own sign-in, profile picker and download. Only dropping or choosing a completed file sends it to Projects. The listing is attribution, not a request for the server to fetch it. The dialog neither monitors downloads nor removes the local file. A browser extension remains an optional future import method, not a requirement.

### Listing links are not download requests

> **Paste a link** to a source that permits it is fetched by the server.

~~**Paste a link** to a source that permits it is fetched by the server.~~

Saving a reference or supplying attribution never initiates a request to that address. Neither the browser nor Projects resolves the host, follows redirects, unfurls the link or loads a remote thumbnail for a bookmark. A person's **Open on site** action, a search through a configured provider, and acquiring file bytes are separate operations.

Default to a completed file the person selects. This includes MakerWorld and Printables; a search result, a third-party integration or a copied link does not authorize direct access. Do not read a site's page, cookies or download history. The optional [local handoff](https://github.com/burdick-dev/prism3d/issues/300) must not be required for import.

> Only dropping or choosing a completed file sends it to Projects.

~~Only dropping or choosing a completed file sends it to Projects.~~

Under [reviewed intake](../development/library-intake.md#transition-from-immediate-3mf-uploads), dropping or choosing a completed file selects it locally. Transfer requires a separate confirmation after checking permission for the selected use, destination and recipients.

Only offer a separate retrieval action for a specifically supported source and operation. Before enabling it, document the current authorization, account scope, attribution obligations and retention limits, including whether Projects may keep a copy. Search, details, retrieval and persistent storage are independent capabilities. The network safeguards above still apply to any permitted retrieval. A source's API terms do not replace [the rights attached to the selected revision](0023-project-app.md#library-intake-and-per-revision-attribution).
