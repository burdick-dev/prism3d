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
- The deployment already runs one service and Postgres. It does not already run a message broker.

## Considered Options

- The browser stores the object and publishes the event itself
- The service stores the file and a Postgres event, then consumes that event
- A new broker and a separate worker
- No in-app path; only desktop slicers start prints

## Decision Outcome

Chosen option: "The service stores the file and a Postgres event, then consumes that event", because the handoff is durable and the printer connection stays in the one service.

The slicer sends the sliced file through the Prism3D API. The service stores the object in S3-compatible storage, records the file, and commits the event with that record. The pending event exists only after that commit. An object left behind by a crash during the upload is not a pending event, and recovering it is a separate mechanism. The same service reads pending events and places the stored file on the print workflow. The workflow uses the printer connection this process already owns. It does not open another one.

The browser does not hold object-storage or queue credentials, and it does not publish the event.

A desktop slicer can still send a job straight to the printer. Prism3D records that job. This event does not become the only way a print can start.

There is no separate message broker. The event lives in Postgres. A broker waits until a consumer has to run outside this process.

### Consequences

- Good, because a crash after the file record and the event have committed still leaves a pending event.
- Good, because the slicer remote integrates by an event instead of by shared page state.
- Bad, because a print can now start from two places, and only the desktop path exists on day one.
- Bad, because the workflow that sends the file to a printer is a later piece of work, not a current issue.

### Confirmation

Review rejects a browser that publishes the event or holds object-storage credentials, a worker that opens its own printer connection, and a new broker added for this handoff.

## Pros and Cons of the Options

### The browser stores the object and publishes the event itself

- Good, because the slicer would not wait on the API after the upload.
- Bad, because the browser would hold storage and queue credentials.

### The service stores the file and a Postgres event, then consumes that event

- Good, because the file and the event commit together, and the connection owner consumes the event.
- Bad, because the service polls or listens inside the process that also holds the printers.

### A new broker and a separate worker

- Good, because a later consumer outside the process would have a familiar queue.
- Bad, because that worker would become a second printer connection, and Helm and Compose would gain a broker before they need one.

### No in-app path; only desktop slicers start prints

- Good, because day one stays smaller.
- Bad, because the slicer remote would have no way to hand a file to a workflow.

## More Information

[ADR 0008](0008-frontend-composition.md) makes the slicer a module-federation remote. [ADR 0001](0001-runtime-baseline.md) still stands: Prism3D does not have to originate every print. Issue 15 stores the file record and does not start a print. Issue 7 records a print a desktop slicer already started. Neither issue builds this workflow.

## Amendments

None.
