# Hand a sliced file to the print workflow with an event

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How does the in-app slicer hand a finished file to a print workflow without opening its own printer connection?

## Decision Drivers

- The slicer finishes as a file, not as a session with the printer.
- One process owns every printer connection.
- A desktop slicer can still start a print on its own.
- The deployment has Postgres. It does not have a message broker.

## Considered Options

- The browser stores the object and publishes the event itself
- The service stores the file and a Postgres event, then consumes that event
- A new broker and a separate worker
- No in-app path; only desktop slicers start prints

## Decision Outcome

Chosen option: "The service stores the file and a Postgres event, then consumes that event", because the handoff is durable and the printer connection stays in the printer service.

The slicer sends the sliced file through the API. That API stores the object in S3-compatible storage, records the file, and commits the event with that record. The pending event exists only after that commit. An object left behind by a crash during the upload is not a pending event, and recovering it is a separate mechanism.

The print workflow reads pending events. When a person has chosen the revision and confirmed, it asks the printer service to upload the file and start the job. The printer service does not consume the event. The workflow does not open a printer connection.

The browser does not hold object-storage or queue credentials, and it does not publish the event.

Slicing never starts a print. It saves a revision and its event. A person starts a print by choosing a revision and confirming.

A desktop slicer can still send a job straight to the printer. Prism3D records that job. This event does not become the only way a print can start.

There is no separate message broker. The event lives in Postgres. A broker waits until a consumer has to run outside this stack.

### Consequences

- Good, because a crash after the file record and the event have committed still leaves a pending event.
- Good, because the slicer remote integrates by an event instead of by shared page state.
- Bad, because a print can start from two places: the desktop slicer, or the workflow.
- Bad, because the in-app path needs both the workflow and the printer service.

### Confirmation

Review rejects a browser that publishes the event or holds object-storage credentials, a worker that opens its own printer connection, and a new broker added for this handoff.

## Pros and Cons of the Options

### The browser stores the object and publishes the event itself

- Good, because the slicer would not wait on the API after the upload.
- Bad, because the browser would hold storage and queue credentials.

### The service stores the file and a Postgres event, then consumes that event

- Good, because the file and the event commit together, and the workflow asks the connection owner to start.
- Bad, because the workflow and the printer service are two processes for one start.

### A new broker and a separate worker

- Good, because a later consumer outside the process would have a familiar queue.
- Bad, because that worker would become a second printer connection, and Helm and Compose would gain a broker before they need one.

### No in-app path; only desktop slicers start prints

- Good, because a desktop-started print does not need the slicer process.
- Bad, because the slicer remote would have no way to hand a file to a workflow.

## More Information

[ADR 0008](0008-frontend-composition.md) makes the slicer a module-federation remote. [ADR 0001](0001-runtime-baseline.md) still stands: Prism3D does not have to originate every print. Issue 15 stores the file record and does not start a print. Issue 7 records a print a desktop slicer already started. Neither issue builds this workflow.

## Amendments

~~None.~~

### Dispatch requires confirmation

> Slicing never starts a print. It saves a revision and its event.

~~Slicing never starts a print. It saves a revision and its event.~~

Saving a sliced revision or staging an immutable standalone artifact in Projects commits **no print event**. Explicit submission may create Production Queue work, not a start. Only an authorized confirmation in Prism3D commits a durable dispatch instruction. That transaction identifies the job, exact revision or artifact, service-resolved storage reference, plate, printer, mapping and confirming profile. Never resolve “latest” or accept a browser-supplied object key.

This replaces the upload-time event and consumer described above. The printer service remains the only connection owner. Its separate print-recorded event identifies the exact managed input, if any, for idempotent retention in Projects. Observing an external job does not authorize file retrieval. See [#31](https://github.com/burdick-dev/prism3d/issues/31) and [#299](https://github.com/burdick-dev/prism3d/issues/299).
