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

- A **connector** is a module in the `project-service`. It searches, reads a model's details and files, and fetches a file. It is not its own service ([ADR 0010](0010-running-services.md)).
- The browse screen draws the results itself: thumbnail, title, author, license. "Add to project" has the server fetch the file into storage and record the origin: the model's URL, the author, the license, and the connector.
- A **connection** belongs to one profile. The credential is stored encrypted, is read only for that profile's requests, and never reaches the browser. A source that allows anonymous use works with no connection.
- **Paste a link** is the fallback for a site with no connector, as far as the site can be read. The server fetch of a pasted link allows only `http` and `https`. It refuses loopback, private and link-local addresses after DNS resolution, connects to the address it checked, and checks again after each redirect. It refuses a redirect to a different host, and it caps the response size and the time. Connectors use fixed hosts and are not subject to these paste rules.
- A connector offers only what its site permits. A site with no supported way to search or download is listed as unsupported, not scraped around.
- Imports store the license text or link with the revision, and the app shows it.

### Consequences

- Good, because one consistent screen covers every source.
- Good, because the server records who imported what, under which account.
- Bad, because each connector is code that follows a site's changes.
- Bad, because a site that forbids automated access gets no connector, and people use "paste a link" or add the file by hand with an origin they enter.

### Confirmation

- A connector's tests run against recorded responses and a disposable fixture, not a live site ([ADR 0005](0005-testing-trophy.md)).
- A test shows a connection's credential never appears in an API response.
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

- Which sites get a connector first is a question for the issue, and depends on each site's published API and terms. Check them before the issue promises one.
- #33 holds the plan and the first connectors.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
