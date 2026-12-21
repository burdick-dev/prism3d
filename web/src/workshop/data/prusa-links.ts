import { type FleetPrinter, type PersonalPrinter, personalPrinter } from "./fleet-printer";
import type { Printer, PrinterModel } from "./printers";
import type { PrusaPrinter } from "./use-prusa-fleet";

export type PrusaLink = { local: Printer; cloud: PersonalPrinter };

function matches(local: Printer, snapshot: PrusaPrinter) {
  return (
    local.model.protocol === "prusalink" &&
    !!snapshot.local_revision &&
    local.connection_revision === snapshot.local_revision
  );
}

/** Only the server can associate machines. Match the exact local connection
 * revision too: an edit may already have arrived on the workshop stream. */
export function combineFleet(printers: Printer[] | null, snapshots: PrusaPrinter[], models: PrinterModel[] | null) {
  const shared = printers ?? [];
  const fleet: FleetPrinter[] = [...shared];
  const links = new Map<string, PrusaLink>();
  const localIndices = new Map(shared.map((printer, index) => [printer.id, index]));
  for (const snapshot of snapshots) {
    const cloud = personalPrinter(snapshot, models);
    const index = snapshot.local_id ? localIndices.get(snapshot.local_id) : undefined;
    if (index === undefined || !matches(shared[index], snapshot)) {
      fleet.push(cloud);
      continue;
    }
    const local = shared[index];
    // Give a private camera its own viewer identity. Losing access must not
    // cause a watched feed to switch to a different, shared source.
    const id = cloud.camera ? cloud.id : local.id;
    const camera = cloud.camera ?? local.camera ?? undefined;
    links.set(id, { local, cloud });
    fleet[index] =
      local.status === "connected"
        ? { ...local, id, camera }
        : { ...cloud, id, name: local.name, location: local.location ?? null, model: local.model, camera };
  }
  return { fleet, links };
}
