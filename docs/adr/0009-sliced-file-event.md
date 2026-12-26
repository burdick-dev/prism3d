# Start a print only through a confirmed command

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
- The deployment runs no message broker, and each app has a database of its own ([ADR 0010](0010-running-services.md#storage-and-events)).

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

Observing an external job does not authorize file retrieval. See [#31](https://github.com/prism3d-app/prism3d/issues/31) and [#299](https://github.com/prism3d-app/prism3d/issues/299).

### How the instruction and the print-recorded event travel

Production calls Machines directly through its [in-process contract](0010-running-services.md#events-between-apps). A start is a command, never a subscription to a job event. The print-recorded notice only prompts a read of Machines' committed history. Projects can replay that history to protect a file, but replay cannot claim a start authorization.

Sharing an executable does not make the stores transactional together. Preserve the [single-use start authorization](../development/README.md#single-use-u1-start-authorization) and existing interruption safeguards. #534 settles the boundary; [#535](https://github.com/prism3d-app/prism3d/issues/535) and [#569](https://github.com/prism3d-app/prism3d/issues/569) implement the contracts and workflow.

- **Production commits the confirmed dispatch instruction** in its own database. It holds the job, the exact revision or artifact and its digest, the service-resolved storage reference, plate, printer and printer revision, mapping, and the confirming profile. It is Production's recovery journal.
- **Machines keeps the authority to start.** Production owns the queue reservation. The printer service must enforce exclusive use of the [physical machine](0010-running-services.md#machines-and-capabilities) across capabilities. It records the single-use claim and the attempt marker in its own database before sending a start. A second capability must not bypass an outstanding claim or an uncertain attempt.
- **The request carries the instruction's id and its exact payload.** The same id with the same payload is answered with the instruction's current status, and never starts a second job. The same id with a different payload is refused.
- **Authority is checked again where the start happens.** Before it claims, the printer service checks the grant, the reservation, the printer revision and that the bed review is still fresh, in that order. Production's confirmation does not stand in for those checks.
- **Status is durable and readable.** The instruction's journal state (Confirmed, Claimed, Expired, Uncertain, Reconciled) is kept by the printer service and readable through the Printers contract. Production resolves a call that never answered by reading that status, never by sending a new start. An Uncertain attempt is never retried. It is reconciled.
- **The request is not queued for later.** A lost reply is not proof of failure: keep the reservation and input protected until the outcome is known. Losing the single-use authorization or reaching its expiry requires a fresh bed review and confirmation if no attempt was made. Neither the module boundary nor a restart extends its lifetime.
- **Projects' input is read through Projects' contract** when the request is confirmed. That read resolves the storage reference. Production keeps no copy of Projects' rows.
- **Machines records a print in its own database.** Projects uses a verified association to protect the exact managed input. Production tracks the workflow outcome separately. A missing, ambiguous or reused printer job id is not evidence of a match. A verified association arriving later must still protect that input without counting a second print. [Reconciliation](0010-running-services.md#when-an-app-is-absent-or-restored) must work even if the application stops before delivering the notice.

### What implementation must reconcile

Production owns reservations and its durable dispatch instruction. Machines owns the single-use claim, attempt marker and equipment outcome. #535 and #569 define and test how a confirmed instruction, cancellation, grant revocation and printer reconfiguration coordinate across separate stores. Fail closed before the attempt marker. After it, reconcile status instead of retrying a start. No event or snapshot restores authorization.

### Consequences

- Good, because a crash after the confirmation has committed still leaves a record to recover from. The record is a recovery journal. It cannot recreate a start authorization and it does not authorise an automatic dispatch: an unused or expired authorization needs a fresh bed review and confirmation, and an uncertain start is reconciled, never retried ([single-use start authorization](../development/README.md#single-use-u1-start-authorization)).
- Good, because the slicer integrates by a stored file and an instruction instead of by shared page state.
- Good, because a slice, an upload or a submission cannot start a machine.
- Bad, because a print can start from two places: the desktop slicer, or a confirmed request.
- Bad, because the in-app path needs Projects, Production and the printer service.
- Bad, because an interrupted start can require reconciliation before another job may use the machine.

### Confirmation

Review rejects a browser that publishes the instruction or holds object-storage credentials, a worker that opens its own printer connection, and a broker added for this handoff. Once the proposal above is confirmed, review also rejects:

- a dispatch request the printer service accepts twice for one instruction id, or accepts with a different payload;
- a claim made without rechecking authority in the printer service;
- an unanswered request resolved by a new start rather than a status read;
- a request queued for delivery after the caller gave up;
- a print-recorded event sent only as a notice with no durable record behind it.

Review also rejects a print event committed by saving, slicing or uploading, and a dispatch instruction committed by Projects or by the printer service.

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
- Bad, because delayed delivery could outlive the authorization. A [broker](0010-running-services.md#an-event-bus-such-as-mqtt) does not remove the need for a single machine owner.

### No in-app path; only desktop slicers start prints

- Good, because a desktop-started print does not need Production.
- Bad, because the slicer would have no way to hand a file on.

## More Information

[ADR 0008](0008-frontend-composition.md) places the slicer inside the Production app. [ADR 0001](0001-runtime-baseline.md) still stands: Prism3D does not have to originate every print. [ADR 0023](0023-project-app.md#standalone-artifacts-and-print-retention) records what Projects keeps.

This record first chose an event committed with the upload and consumed by a print workflow. That is now the second considered option.

## Amendments

While this record is proposed, edit the sections above in place ([Proposed until Milestone 1](README.md#proposed-until-milestone-1)). Once it is accepted, this section is append only and the sections above are not edited. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
