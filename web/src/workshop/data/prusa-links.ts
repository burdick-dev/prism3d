import { rotated } from "./camera";
import { type FleetPrinter, type PersonalPrinter, personalPrinter } from "./fleet-printer";
import type { Printer, PrinterModel } from "./printers";
import { type Supplements, supplements } from "./prusa-supplements";
import type { PrusaPrinter } from "./use-prusa-fleet";

export type PrusaLink = {
  local: Printer;
  cloud: PersonalPrinter;
  fresh: boolean;
  lastCloud?: number | undefined;
  expires?: number;
  extra?: Supplements | undefined;
};

/** A linked printer's own camera replaces Connect stills even when cloud
 * readings lead. A private Buddy3D override alone isn't a PrusaLink camera. */
export function snapshotSource(printer: FleetPrinter, links?: ReadonlyMap<string, PrusaLink>) {
  const link = links?.get(printer.id);
  if (link?.local.camera) return;
  const source = "snapshot" in printer ? printer.snapshot : link?.cloud.snapshot;
  // Connect can load first. Wait for the matching local revision before
  // deciding whether this linked printer needs a cloud picture.
  if (source?.local_id && !link) return;
  return source?.cloud_snapshots === true ? source : undefined;
}

// Keep the live deadlines in step with prusa_poll_due, including attention states
// during fallback. An unchanged fleet response need not trigger a React render.
function liveSeconds(local: Printer, cloud: PersonalPrinter) {
  if (local.status === "connected") {
    if (local.job_state === "printing") return 30;
    return local.job_state === "paused" ? 60 : 300;
  }
  if (cloud.reading.tone === "printing") return 30;
  return cloud.reading.filter === "attention" ? 60 : 300;
}

// Only a check that actually saw the printer can supersede a local sighting.
function cloudSighting(local: Printer, cloud: PersonalPrinter, now: number) {
  const { checked_at, online } = cloud.snapshot;
  if (!checked_at || online !== true || cloud.reading.tone === "offline") return;
  const at = Date.parse(checked_at) / 1000;
  if (at >= (local.offline_since ?? 0) && at <= now / 1000) return at;
  return undefined;
}

function connection(local: Printer, cloud: PersonalPrinter, now: number): PrusaLink {
  const lastCloud = cloudSighting(local, cloud, now);
  const link: PrusaLink = { local, cloud, fresh: false, lastCloud };
  if (lastCloud == null || cloud.snapshot.stale) return link;
  const checked = lastCloud * 1000;
  const hardwareUntil = checked + 86_400_000;
  if (now >= hardwareUntil) return link;
  const liveUntil = checked + liveSeconds(local, cloud) * 1000;
  link.fresh = now < liveUntil;
  if (link.fresh) link.expires = liveUntil;
  if (local.status === "connected") {
    link.extra = supplements(local, cloud, lastCloud, link.fresh);
    if (!link.fresh && link.extra) link.expires = hardwareUntil;
  }
  return link;
}

function fallback({ cloud, fresh }: PrusaLink): PersonalPrinter {
  if (fresh) return cloud;
  // Preserve the private camera and polling identity, but never count an
  // expired job as live or put its readings on a camera overlay.
  return {
    ...cloud,
    reading: { filter: "offline", tone: "offline", label: "Offline" },
    progress: null,
    remaining: null,
    estimatedEnd: null,
    temperatures: [],
    firmware: null,
    diameter: null,
  };
}

function linkedPrinter(link: PrusaLink, id: string) {
  const { local, cloud, extra } = link;
  const camera = cloud.camera ?? local.camera ?? undefined;
  if (local.status !== "connected") {
    return { ...fallback(link), id, name: local.name, location: local.location ?? null, model: local.model, camera };
  }
  // Camera overlays and fleet sorting use the same job values as the card.
  const display = { ...local, id, camera };
  if (extra?.progress != null) display.job_progress = extra.progress / 100;
  if (extra?.remaining != null) display.remaining_seconds = extra.remaining;
  return display;
}

function matches(local: Printer, snapshot: PrusaPrinter) {
  return (
    local.model.protocol === "prusalink" &&
    !!snapshot.local_revision &&
    local.connection_revision === snapshot.local_revision
  );
}

/** Apply shared rotation before linking. A private Buddy3D override has its own orientation. */
function sharedView(printer: Printer) {
  const { camera, camera_rotation } = printer;
  if (!camera || camera_rotation === undefined) return printer;
  return { ...printer, camera: rotated(camera, camera_rotation) };
}

/** The shared printer a snapshot is linked to, and where it sits in the fleet. */
function linkedLocal(snapshot: PrusaPrinter, shared: Printer[], indices: Map<string, number>) {
  const index = snapshot.local_id ? indices.get(snapshot.local_id) : undefined;
  const local = index === undefined ? undefined : shared[index];
  return index !== undefined && local && matches(local, snapshot) ? { index, local } : undefined;
}

/** Only the server can associate machines. Match the exact local connection
 * revision too: an edit may already have arrived on the workshop stream. */
export function combineFleet(
  printers: Printer[] | null,
  snapshots: PrusaPrinter[],
  models: PrinterModel[] | null,
  now = Date.now(),
) {
  const shared = (printers ?? []).map(sharedView);
  const fleet: FleetPrinter[] = [...shared];
  const links = new Map<string, PrusaLink>();
  let expires = Infinity;
  const localIndices = new Map(shared.map((printer, index) => [printer.id, index]));
  for (const snapshot of snapshots) {
    const cloud = personalPrinter(snapshot, models);
    const linked = linkedLocal(snapshot, shared, localIndices);
    if (!linked) {
      fleet.push(cloud);
      continue;
    }
    const { index, local } = linked;
    // Give a private camera its own viewer identity. Losing access must not
    // cause a watched feed to switch to a different, shared source.
    const id = cloud.camera ? cloud.id : local.id;
    const link = connection(local, cloud, now);
    if (link.expires) expires = Math.min(expires, link.expires);
    links.set(id, link);
    fleet[index] = linkedPrinter(link, id);
  }
  return { fleet, links, expires };
}
