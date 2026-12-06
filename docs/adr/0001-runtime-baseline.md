# 0001. Runtime baseline

- Status: Accepted

## Decision

Prism3D is one Rust service that owns every printer connection, plus a WASM screen. Go is not part of the service unless a later ADR says a piece cannot live here.

Workshop records live in Postgres. Files live in S3-compatible object storage. The service may emit OpenTelemetry for its own health. The workshop screen does not read that telemetry.

A desktop slicer starts a print by sending it to a printer. Prism3D observes that print. It is not required to originate one.

Kubernetes runs the service. Printers, jobs, and spools are rows in the application database, not Kubernetes objects.

## Why

Two processes must not both hold a session to the same printer. The cluster is a place to run the service, not a second database. The slicers people already use are the way a print starts until Prism3D has a reason to start one itself.

## Consequences

The first crate is a Rust workspace with a single connection owner. A second replica that also connects to printers is a bug.

Do not add virtual printers, a browser slicer, or a community-site integration in order to satisfy this baseline. Do not copy PrintBuddy source in. Learn the behavior, then implement it here.
