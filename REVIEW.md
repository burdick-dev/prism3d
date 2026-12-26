# Reviewing Prism3D changes

Report defects the diff introduces or makes worse. For each finding, point to the
changed code, describe a concrete failure and its consequence, and suggest the
smallest correction that addresses the cause. Group repeated instances of one
defect. A review with no actionable findings is fine.

## What to check

- **Access and equipment.** Trace the caller's authority to the actual read,
  write or command. Check revocation and device replacement between validation
  and use. A timeout, restart or replay must not repeat a physical command.
- **Data and recovery.** Look for lost or duplicated jobs, measurements or
  inventory changes after interruption. Check migration and query behavior on
  both SQLite and PostgreSQL. A move or expired reference does not prove that
  bytes are safe to delete while another reader, owner or snapshot needs them.
- **Module boundaries.** Check the [ownership rules](docs/development/code-structure.md#repository-layout).
  Modules use published contracts, not each other's tables. An unavailable
  dependency is not the same as a deliberately omitted app.
- **User workflows.** Look for stale responses after a selection or permission
  changes, leaked subscriptions, lost edits, and inaccessible controls or
  recovery paths. Describe what a user can no longer do.
- **CI and distribution.** Check trust boundaries, secret exposure, skipped
  required checks, product selection, persistent data and upgrade compatibility.

Apply the [test review rules](docs/development/testing.md#review). Ask which
test would catch the failure, including refusal and recovery. Flag a test gap
with a specific counterexample, not a request for more coverage in general.

Skip style preferences, speculative abstractions, unrelated cleanup and
diagnostics already enforced by CI. Report a bypass or blind spot in a check
when it has a concrete consequence.
