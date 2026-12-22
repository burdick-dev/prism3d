# Hand a sliced file to the print workflow with an event

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-06

## Context and Problem Statement

How does a sliced file become a print, without the slicer or the file store opening a printer connection, and without a slice or an upload starting one?

## Decision Drivers

- The slicer finishes as a file, not as a session with the printer.
- One process owns every printer connection.
- A desktop slicer can still start a print on its own.
- Saving a file must never start a print.
- The deployment has no message broker today.

## Considered Options

- The browser stores the object and publishes the event itself
- The service stores the file and commits a print event with the upload
- The service stores the file, and only a confirmed request commits a dispatch instruction
- A new broker and a separate worker
- No in-app path; only desktop slicers start prints

## Decision Outcome

Chosen option: "The service stores the file, and only a confirmed request commits a dispatch instruction", because the handoff is durable, a person decides when a print starts, and the printer connection stays in the printer service.

**Who does what** ([ADR 0010](0010-running-services.md)):

- **Projects stores the selected input.** That is a sliced revision or an immutable standalone artifact. Projects checks access to it and resolves its storage reference.
- **Production owns explicit submissions and the queue.** It also owns the confirmed dispatch instruction.
- **The printer service alone dispatches.** It uploads the file and starts the job when asked, and it is the only owner of a printer connection. Its separate print-recorded event identifies the exact managed input, if any, for idempotent retention in Projects.

A release without Production has no in-app handoff. In a release that includes Printers, a desktop slicer can still send a job straight to the printer, and the printer service records that job. This handoff does not become the only way a print can start.

The browser does not hold object-storage or queue credentials, and it does not publish the instruction.

### Dispatch requires confirmation

Saving a sliced revision or staging an immutable standalone artifact in Projects commits **no print event**. Explicit submission may create Production Queue work, not a start. Only an authorized confirmation in Production commits a durable dispatch instruction. That transaction identifies the job, exact revision or artifact, service-resolved storage reference, plate, printer, mapping and confirming profile. Never resolve “latest” or accept a browser-supplied object key.

Observing an external job does not authorize file retrieval. See [#31](https://github.com/burdick-dev/prism3d/issues/31) and [#299](https://github.com/burdick-dev/prism3d/issues/299).

### What is still open

- **How the instruction and the print-recorded event travel** between Production, Projects and the printer service. Today the services share one Postgres and there is no broker. [#534](https://github.com/burdick-dev/prism3d/issues/534) decides the transport for data-owning backends that no longer share a database, and edits this record then. That decision comes before the databases are separated. An event bus such as MQTT is among the options it weighs, and this record does not rule one out as the transport.
- **Whether Production runs as a process of its own.** Its server code sits in the `prism3d` server today. [#569](https://github.com/burdick-dev/prism3d/issues/569) covers that boundary. Who owns each step above does not depend on the answer.

### Consequences

- Good, because a crash after the confirmation has committed still leaves a record to recover from. The record is a recovery journal. It cannot recreate a start authorization and it does not authorise an automatic dispatch: an unused or expired authorization needs a fresh bed review and confirmation, and an uncertain start is reconciled, never retried ([single-use start authorization](../development/README.md#single-use-u1-start-authorization)).
- Good, because the slicer integrates by a stored file and an instruction instead of by shared page state.
- Good, because a slice, an upload or a submission cannot start a machine.
- Bad, because a print can start from two places: the desktop slicer, or a confirmed request.
- Bad, because the in-app path needs Projects, Production and the printer service.

### Confirmation

Review rejects a browser that publishes the instruction or holds object-storage credentials, a worker that opens its own printer connection, and a broker added for this handoff ahead of [#534](https://github.com/burdick-dev/prism3d/issues/534)'s decision. Review also rejects a print event committed by saving, slicing or uploading, and a dispatch instruction committed by Projects or by the printer service.

## Pros and Cons of the Options

### The browser stores the object and publishes the event itself

- Good, because the slicer would not wait on the API after the upload.
- Bad, because the browser would hold storage and queue credentials.

### The service stores the file and commits a print event with the upload

- Good, because the file and the event commit together.
- Bad, because every saved slice would leave a pending event, when saving a file is not a decision to print it.

### The service stores the file, and only a confirmed request commits a dispatch instruction

- Good, because the instruction names the exact input, plate and printer a person confirmed.
- Bad, because one start crosses Projects, Production and the printer service.

### A new broker and a separate worker

- Good, because a later consumer outside the process would have a familiar queue.
- Bad, because that worker would become a second printer connection, and Helm and Compose would gain a broker before they need one.

### No in-app path; only desktop slicers start prints

- Good, because a desktop-started print does not need the slicer process.
- Bad, because the slicer would have no way to hand a file on.

## More Information

[ADR 0008](0008-frontend-composition.md) places the slicer inside the Production app. [ADR 0001](0001-runtime-baseline.md) still stands: Prism3D does not have to originate every print. [ADR 0023](0023-project-app.md#standalone-artifacts-and-print-retention) records what Projects keeps.

This record first chose an event committed with the upload and consumed by a print workflow. That is now the second considered option.

## Amendments

While this record is proposed, edit the sections above in place ([Proposed until Milestone 1](README.md#proposed-until-milestone-1)). Once it is accepted, this section is append only and the sections above are not edited. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
