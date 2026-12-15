# Keep server data in TanStack Query and refresh it from a change stream

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-14

## Context and Problem Statement

The filament app reads its data with a small hand-written hook, `useLoad`. Each page reads again every time it opens and shows nothing until the answer comes. Coming back to My spools from a spool showed a near-blank page (#269). Fixes have been added one page at a time:

- a hook that remembered the last answer (#269);
- a `revision` counter to read again after linking;
- a `useRef` holding One place's last answer.

These fixes disagree on what to show when a read fails. Some hide what they had, and some keep it without saying it may be old (#269 review).

Most of this data barely changes. A spool's details, places and drying runs change when a person edits them. Besides that, only the weight left changes while a printer uses a spool, along with the moves and drying an AMS reports. The service already hears those printer changes as they happen: the printer service tells it through Postgres `NOTIFY` (`printer_positions`, `job_usage`, `ams_drying`). The browser hears nothing, so it has to ask again. The workshop's printer list and print history poll on a timer for the same reason.

How should the web app hold the data it reads from the services, and how does it learn that the data changed?

## Decision Drivers

- Coming back to a page shows what it had at once.
- Read as little as possible: read again only what changed.
- A change made in one tab, by a printer or by another person shows up without reloading.
- One way to read, cache and refresh data, not one per page.
- One writer for each table (ADR 0010, ADR 0015), and no message broker (ADR 0009, ADR 0010).
- One origin and one sign-in (ADR 0004, ADR 0008). The filament service never sees the session (ADR 0015).
- Tests fake only the API and run against real Postgres on the server (ADR 0005).

## Considered Options

- TanStack Query, refreshed by a Server-Sent Events change stream fed from Postgres `NOTIFY`
- Keep the hand-written hooks, and read again on every visit
- TanStack Query, refreshed by polling
- SWR, refreshed by the same change stream
- A client state store, such as Redux or Zustand, holding server data
- HTTP caching only (`Cache-Control` and `ETag`)
- A WebSocket instead of Server-Sent Events

## Decision Outcome

Chosen option: "TanStack Query, refreshed by a Server-Sent Events change stream fed from Postgres `NOTIFY`", because pages draw at once from what was read before, and the server says what changed instead of the browser asking again.

### Reading and writing

- Every read from a service goes through TanStack Query, in a hook per resource. A component never calls `fetch` itself.
- Each app has one query client: the filament app at `/filament`, and later the workshop shell.
- A query's key names what it reads, so a change can name what it makes old:
  - `["shelf"]` and `["used up"]` for My spools;
  - `["spool", code]` for one spool;
  - `["places"]`, `["place", id]` and `["place climate"]` for Places;
  - `["catalog", ...]` for the catalog.
- Data is kept, not re-read, while the change stream is connected. Spools, places and drying stay fresh for 5 minutes. The catalog's own data changes only with a new image (ADR 0018), so it stays fresh until the page reloads. Its answers also carry how many spools you own of each filament and color, so a change to spools marks the catalog queries old as well.
- What is shown while reading again is the last answer. A failed read shows its error above that answer and says the answer may be out of date. It never hides the answer, and it never shows it without saying so.
- A write uses a mutation. When its answer has the same shape a query reads, as a spool's change answers the spool, the answer replaces that query's entry. An answer with less in it, such as a rename that answers only an id, never replaces an entry: the query is marked old instead. Every write also marks as old every query the change touches, so those queries read again in the background. Moving a spool, for example, marks its spool, the shelf, both places, and the catalog's owned counts.
- The address keeps filters and views, as it does today. Component state keeps what only one screen needs. No other client store is added.

### The change stream

- `GET /api/filament/events` is a Server-Sent Events stream (`text/event-stream`), behind the same proxy and sign-in check as the rest of `/api/filament`.
- An event names what changed, never its content: `spools` with spool codes, `places` with place ids, `drying` with spool codes. The browser reads the content through the normal API, so what it may see is decided in one place. When there are too many ids for one notice, the event names only the kind, and the browser marks every query of that kind as old.
- The filament service is the only writer of these tables. Every write it commits sends `NOTIFY filament_changes` in the same transaction: a person's edit through its API, a printer report it applies, used filament, and AMS drying. Row triggers on the tables send the notice, so no write path can forget it. A notice is sent only when the write commits.
- Each filament service process listens on `filament_changes` before it serves, and sends each notice to the streams open on it. Several copies of the service each hear every notice, so no broker is needed.
- When a process's listener loses its database connection and listens again, notices may have been missed in between. The process then sends every stream open on it a `reset` event, and the browser marks every query old, as after a reconnect.
- The stream sends a comment every 25 seconds, so the proxy and the browser keep it open. The service ends a stream after 15 minutes. The browser reconnects by itself, and the proxy checks the sign-in again on each reconnect. A stream never outlives a session by more than 15 minutes.
- Each time the stream opens, the first time included, the browser marks old every query whose read started before it opened, since a change could have been committed while no stream was listening. On the first open, that is only what the page read while the stream was connecting. After a reconnect, it is every query.
- Whenever an event, a `reset` or the stream opening marks a query old, a read of it still on its way is started again, whether or not the query has an answer yet. That read may have been answered before the change committed. Marking it old alone does not restart it: TanStack Query lets an in-flight read with no cached answer run on.
- When the stream drops, the browser marks every query old, and until it is back no answer counts as fresh. So while the stream is down, coming back to the window or to a page reads again, as it does today.
- The workshop shell can use the same pattern for prism3d's own data, such as printers and print history, in place of its polling. That stream is prism3d's, and it is decided when that polling is replaced.

### Consequences

- Good, because coming back to any page draws at once, and only what changed is read again.
- Good, because a printer using a spool, or an edit in another tab, shows up within moments without a reload.
- Good, because a failed read behaves the same on every page.
- Good, because the stream reuses Postgres `NOTIFY`, which the services already use, and adds no broker.
- Bad, because the filament app gains a runtime dependency, about 13 kB compressed.
- Bad, because each write must name the queries it makes old. A missing name leaves a page out of date until the stream or focus reads it again.
- Bad, because every page's reads and writes move to the new hooks, and each test renders with its own query client.
- Bad, because each open tab holds one more connection, and the proxy must not buffer the stream.

### Confirmation

Review rejects:

- a component that calls `fetch` for service data outside a query hook;
- a timer that re-reads filament data;
- a second client state library;
- an event that carries a spool's or place's content;
- a `NOTIFY filament_changes` sent outside the transaction of the write it reports;
- a stream without its heartbeat, its 15-minute end, or its `reset` after the listener reconnects;
- a mutation answer written into a query whose shape it does not have;
- a page that hides its last answer when a read fails.

The service's stream is tested against real Postgres. A committed write sends its event; a rolled-back write sends none; a listener that reconnects sends `reset`. The web tests fake the API and the event source, and they check that an event reads again only the queries it names.

## Pros and Cons of the Options

### TanStack Query, refreshed by a Server-Sent Events change stream fed from Postgres `NOTIFY`

- Good, because caching, sharing a read between components, retries and marking queries old come from one library.
- Good, because Server-Sent Events are plain HTTP on the same origin, reconnect by themselves, and need nothing in the browser beyond `EventSource`.
- Bad, because it adds a dependency and a long-lived request to the proxy.

### Keep the hand-written hooks, and read again on every visit

- Good, because it adds nothing.
- Bad, because every page waits on a read, and each fix for that is written again by hand.

### TanStack Query, refreshed by polling

- Good, because it needs no server change.
- Bad, because it reads on a timer whether anything changed or not, and a printer's change shows up only on the next poll.

### SWR, refreshed by the same change stream

- Good, because it is smaller.
- Bad, because its mutations and its marking of queries as old by key are weaker, so each write's refresh is more code.

### A client state store, such as Redux or Zustand, holding server data

- Good, because one store could hold any state.
- Bad, because caching, reading again, retries and request sharing would all be written by hand on top of it.

### HTTP caching only (`Cache-Control` and `ETag`)

- Good, because the browser does it.
- Bad, because a kept answer cannot know that an edit made it old, and an `ETag` still waits on the server for each visit.

### A WebSocket instead of Server-Sent Events

- Good, because it could also carry writes.
- Bad, because writes already go through the API. The stream only needs to go one way, and a WebSocket needs its own reconnect and its own handling in the proxy.

## More Information

- ADR 0004 (sign-in), ADR 0008 (frontends on one origin), ADR 0009 and ADR 0010 (events in Postgres, no broker), ADR 0015 (the filament service behind the proxy).
- #269 kept the last answer for My spools by hand. Its review notes are fixed when My spools moves to TanStack Query.
- Look at this again if a page needs data from more than one service in one view, or if the number of open tabs makes connections a concern.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
