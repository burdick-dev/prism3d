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

Most of this data barely changes. A spool's details, places and drying runs change when a person edits them. Besides that, only the weight left changes while a printer uses a spool, along with the moves and drying an AMS reports. The service already hears those printer changes as they happen. When this record was written, the printer service told it through Postgres `NOTIFY` (`printer_positions`, `job_usage`, `ams_drying`) on the database they shared. The browser hears nothing, so it has to ask again. The workshop's printer list and print history poll on a timer for the same reason.

How should the web app hold the data it reads from the services, and how does it learn that the data changed?

## Decision Drivers

- Coming back to a page shows what it had at once.
- Read as little as possible: read again only what changed.
- A change made in one tab, by a printer or by another person shows up without reloading.
- One way to read, cache and refresh data, not one per page.
- One writer for each table (ADR 0010, ADR 0015), and no message broker (ADR 0009, ADR 0010).
- One origin and one sign-in (ADR 0004, ADR 0008). The filament service never sees the session (ADR 0015).
- Tests fake only the API and run against the real databases on the server (ADR 0005).

## Considered Options

- TanStack Query Core, refreshed by each app's Server-Sent Events stream
- Keep the hand-written hooks, and read again on every visit
- TanStack Query, refreshed by polling
- SWR, refreshed by the same change stream
- A client state store, such as Redux or Zustand, holding server data
- HTTP caching only (`Cache-Control` and `ETag`)
- A WebSocket instead of Server-Sent Events

## Decision Outcome

Chosen option: "TanStack Query Core, refreshed by each app's Server-Sent Events stream", because the browser can show the last answer immediately and refresh only what changed. This is the browser contract, not a choice of [transport between backend modules](0010-running-services.md#events-between-apps).

### Reading and writing

Use TanStack Query's framework-free core (`@tanstack/query-core`) in the [shared web runtime](0008-frontend-composition.md#the-element-contract), replacing `@tanstack/react-query`. A cache written from scratch around signals would also avoid a framework binding, but would have to implement request sharing, invalidation and retries again.

One query client serves the whole browser document, including elements from other apps. Changing routes or replacing a page layout in that document keeps the cache. A reload or new tab starts fresh. On sign-out or a change of session or profile, detach observers, cancel pending reads and discard the old client and its cache. Never let a late answer reach the new client or the new person's screen.

The owning app defines each resource's key, read and mutations. A Lit `ReactiveController` subscribes to a Query Core `QueryObserver` and calls `requestUpdate()` on the element when the result it uses changes. These notifications are the element's signals, not a second store or a separate signals library. Subscribe on connection, switch subscriptions when the key changes and unsubscribe on disconnect. Two elements showing the same spool share one in-flight read.

Prefix each key with the owning app and include all inputs that change the answer. For example, the same spool is `["filament", "spool", code]` in My spools and on a printer card. The shelf is `["filament", "shelf"]`. A change to that spool updates or invalidates only the affected keys under `["filament"]`, not the printer list.

The browser's cache and [module loading](0008-frontend-composition.md#loading-a-published-element) are independent of event transport. The runtime follows one change stream per owning app whose live data the document uses. A spool on a printer card follows Filament's changes even when no Filament page is open. Elements never open their own streams.

In the stream rules below, **“every query” means every query under that owner's prefix**. A reset, drop or reconnect affects only that owner's keys. If its stream cannot be reached, treat only those answers as stale until it returns. Refresh affected active queries on recovery, leaving unrelated apps' freshness and pending reads alone.

- While Filament's stream is connected, spools, places and drying stay fresh for 5 minutes unless invalidated. The catalog's own data changes only with a new image (ADR 0018), so it stays fresh until the document reloads. Its answers also carry how many spools you own of each filament and color, so a change to spools marks the catalog queries old as well.
- What is shown while reading again is the last answer. A failed read shows its error above that answer and says the answer may be out of date. It never hides the answer, and it never shows it without saying so.
- A write uses a mutation. When its answer has the same shape a query reads, as a spool's change answers the spool, the answer replaces that query's entry. An answer with less in it, such as a rename that answers only an id, never replaces an entry: the query is marked old instead. Every write also marks as old every query the change touches, so those queries read again in the background. Moving a spool, for example, marks its spool, the shelf, both places, and the catalog's owned counts.
- The address keeps filters and views. An element keeps its own transient state, such as an open editor. No other client store is added.

### The change stream

- `GET /api/filament/events` is a Server-Sent Events stream (`text/event-stream`), behind the same proxy and sign-in check as the rest of `/api/filament`.
- An event names what changed, never its content: `spools` with spool codes, `places` with place ids, `drying` with spool codes. The browser reads the content through the normal API, so what it may see is decided in one place. When there are too many ids for one notice, the event names only the kind, and the browser marks every query of that kind as old.
- Filament alone writes its tables. Every write path, including API edits, machine observations, usage and AMS drying, emits an in-process notice after commit, never on rollback. [#540](https://github.com/prism3d-app/prism3d/issues/540) checks this on each supported database.
- The browser stream translates notices into events the caller may see. If delivery falls behind or notices may have been missed, send `reset` to affected streams. On application restart, clients reconnect and refresh.
- Backend subscribers receive [best-effort Rust notifications](0010-running-services.md#events-between-apps) directly. They catch up on durable facts through the owner's contract, never through a browser stream. An SSE `reset` refreshes browser data; it does not advance a backend reader's cursor.
- The stream sends a comment every 25 seconds, so the proxy and the browser keep it open. The service ends a stream after 15 minutes. The browser reconnects by itself, and the proxy checks the sign-in again on each reconnect. A stream never outlives a session by more than 15 minutes.
- Each time the stream opens, the first time included, the browser marks old every query whose read started before it opened, since a change could have been committed while no stream was listening. On the first open, that is only what the page read while the stream was connecting. After a reconnect, it is every query.
- Whenever an event, a `reset` or the stream opening marks a query old, a read of it still on its way is started again, whether or not the query has an answer yet. That read may have been answered before the change committed. Marking it old alone does not restart it: TanStack Query lets an in-flight read with no cached answer run on.
- When the stream drops, the browser marks every query old, and until it is back no answer counts as fresh. So while the stream is down, coming back to the window or to a page reads again, as it does today.

### The workshop's stream

The workshop's printer list and its history graphs follow the same pattern, from Prism3D's own stream. It differs in one way: an event carries the printer itself.

- `GET /api/printers/events` is Prism3D's stream, behind its sign-in like the rest of its API. It has the same heartbeat, 15-minute end and `reset` as the filament stream.
- A `printer` event carries a changed printer as one entry of `GET /api/printers` shows it, and the browser puts it in place in the list. A `removed` event names a printer no longer saved. A `sampled` event names the printers with a new history sample, and the browser reads again only the open graphs of those printers.
- The event carries the printer because, while it prints, a printer's status changes about every two seconds. A notice that only named it would have the browser read the whole list about as often as it polled. What a caller may see is still decided in one place: the stream sends the same view the list answers.
- A committed write to `printers` or `jobs` announces the printer's id in-process, after the commit. An update that leaves a row as it was is not announced, so a poll that finds nothing new sends nothing.
- [Observations](0013-sampled-readings.md#graphs-and-retention) announces committed changes to measurement history. Machines translates them into `sampled` notices for affected printers the caller can see. The browser still requests graphs from the printer history API.
- A printer's plate image and finish photo are kept in the printer service's memory, not in a table. Its session announces a picture kept or forgotten itself.
- The printer service runs as one replica ([ADR 0010](0010-running-services.md)), so it needs no `NOTIFY`. It reads each changed printer once and sends it to every stream open on it.
- An event that arrives while the list is being read is not lost to that read, and does not restart it. The browser applies the event to the list it has, and again, in order, over the read's answer, which may have been taken before the event. A read is never stopped for an event, so a stream busy with polls cannot keep the list from being read. A read that fails leaves the list as the events left it. While there is no list yet, or its last read failed, an event does not change it or hide that it could not be read: it has the list read, unless a read is on its way.
- Clearing a printer's history through Observations announces `sampled` too, so an open graph reads again.
- When the stream opens, drops or sends `reset`, the browser reads the list and the open graphs again. While the stream is down, the list is read every two seconds and an open graph every minute, as before the stream.

### Consequences

- Good, because coming back to any page draws at once, and only what changed is read again.
- Good, because a printer using a spool, or an edit in another tab, shows up within moments without a reload.
- Good, because a failed read behaves the same on every page.
- Good, because the same browser stream works on SQLite and Postgres without a broker or `NOTIFY`.
- Bad, because the shared runtime must connect Query Core observers to Lit elements and manage their lifetimes.
- Bad, because each write must name the queries it makes old. A missing name leaves a page out of date until the stream or focus reads it again.
- Bad, because each test needs a fresh runtime so one test's cached answers cannot affect another.
- Bad, because each document holds a connection per app whose live data it uses, and the proxy must not buffer the streams.

### Confirmation

Review rejects:

- a page that loads data for its elements, an element that bypasses the runtime for service data, or a separate cache for an embedded element;
- a timer that re-reads filament data, or printers while the workshop's stream is open;
- a second client state library;
- an event that carries a spool's or place's content, or a printer in any shape other than the list's;
- an announcement sent before the write it reports commits, or for a write that rolled back;
- a `NOTIFY` or `LISTEN` on a channel another app uses;
- a stream without its heartbeat, its 15-minute end, or its `reset` after announcements may have been missed;
- a mutation answer written into a query whose shape it does not have;
- a page that hides its last answer when a read fails.

Each service's stream is tested against both of its databases. A committed write sends its event; a rolled-back write sends none; a process that may have missed announcements sends `reset`. The web tests fake the API and the event source, and they check that an event reads again only the queries it names. For the workshop, they check that a `printer` event changes the list without reading it, and that the list is read on a timer only while the stream is down.

## Pros and Cons of the Options

### TanStack Query Core, refreshed by each app's Server-Sent Events stream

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

- ADR 0004 (sign-in), ADR 0008 (frontends on one origin), ADR 0009 and ADR 0010 (events between apps, no broker), ADR 0015 (the filament service behind the proxy).
- #269 kept the last answer for My spools by hand. Its review notes are fixed when My spools moves to TanStack Query.
- Look at this again if a page needs data from more than one service in one view, or if the number of open tabs makes connections a concern.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
