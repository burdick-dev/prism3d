import type { DataOwner, Mutation, RequestContext, Resource, ResourceUpdate } from "@prism3d/shared/runtime";
import { printers } from "./view";

export type Camera = {
  kind: "rtsp" | "webrtc" | "mjpeg" | "usb" | "snapshot" | "unsupported";
  shown?: string;
  buddy?: object;
  mjpeg_fallback?: boolean;
  revision?: string;
  orientation?: { rotation: number; flip_horizontal: boolean; flip_vertical: boolean; revision?: string };
};

export type OverlayPrinter = {
  id: string;
  name: string;
  model: { name: string };
  status?: string | null;
  job_state?: string | null;
  job_name?: string | null;
  job_progress?: number | null;
  print_duration?: number | null;
  remaining_seconds?: number | null;
  plate_cleared?: boolean;
  toolheads?: { active: boolean; temperature: number | null }[];
  nozzle_temp?: number | null;
  bed_temp?: number | null;
  chamber_temp?: number | null;
  details?: { preparing?: string | boolean | null; layer?: number | null; total_layers?: number | null };
  camera?: Camera | null;
  camera_rotation?: number;
  overlay_revision?: string[];
};

export class OverlayError extends Error {
  constructor(readonly status: number) {
    super(`Overlay request failed (${status})`);
  }
}

async function request(context: RequestContext, path: string, init?: RequestInit) {
  const response = await context.request(path, init);
  if (!response.ok) throw new OverlayError(response.status);
  return response;
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

const string = (value: unknown): value is string => typeof value === "string";
const number = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const boolean = (value: unknown): value is boolean => typeof value === "boolean";
const optional = (value: unknown, valid: (input: unknown) => boolean) => value === undefined || valid(value);
const nullable = (value: unknown, valid: (input: unknown) => boolean) => value == null || valid(value);
const listOf = (value: unknown, valid: (input: unknown) => boolean) => Array.isArray(value) && value.every(valid);

const cameraKinds = new Set(["rtsp", "webrtc", "mjpeg", "usb", "snapshot", "unsupported"]);

function validCamera(value: unknown) {
  if (!object(value)) return false;
  const { kind, shown, buddy, mjpeg_fallback, revision, orientation } = value;
  return (
    string(kind) &&
    cameraKinds.has(kind) &&
    optional(shown, string) &&
    optional(buddy, object) &&
    optional(mjpeg_fallback, boolean) &&
    optional(revision, string) &&
    optional(orientation, validOrientation)
  );
}

function validOrientation(value: unknown) {
  if (!object(value)) return false;
  const { rotation, flip_horizontal, flip_vertical, revision } = value;
  return (
    number(rotation) &&
    boolean(flip_horizontal) &&
    boolean(flip_vertical) &&
    (revision === undefined || string(revision))
  );
}

function validDetails(value: unknown) {
  if (!object(value)) return false;
  const { preparing, layer, total_layers } = value;
  return (
    (preparing == null || string(preparing) || boolean(preparing)) &&
    [layer, total_layers].every((reading) => reading == null || number(reading))
  );
}

function validToolhead(value: unknown) {
  if (!object(value)) return false;
  const { active, temperature } = value;
  return boolean(active) && (temperature === null || number(temperature));
}

function validPrinter(value: unknown): value is OverlayPrinter {
  return object(value) && validIdentity(value) && validReadings(value) && validEquipment(value);
}

function validIdentity({ id, name, model }: Record<string, unknown>) {
  return string(id) && id.length > 0 && string(name) && object(model) && string(model["name"]);
}

function validReadings(value: Record<string, unknown>) {
  const {
    status,
    job_state,
    job_name,
    job_progress,
    print_duration,
    remaining_seconds,
    nozzle_temp,
    bed_temp,
    chamber_temp,
  } = value;
  return (
    [status, job_state, job_name].every((text) => nullable(text, string)) &&
    [job_progress, print_duration, remaining_seconds, nozzle_temp, bed_temp, chamber_temp].every((reading) =>
      nullable(reading, number),
    )
  );
}

function validEquipment(value: Record<string, unknown>) {
  const { plate_cleared, toolheads, details, camera, camera_rotation, overlay_revision } = value;
  return (
    optional(plate_cleared, boolean) &&
    optional(toolheads, (heads) => listOf(heads, validToolhead)) &&
    optional(details, validDetails) &&
    nullable(camera, validCamera) &&
    optional(camera_rotation, number) &&
    optional(overlay_revision, (revision) => listOf(revision, string))
  );
}

function payload({ data }: MessageEvent<unknown>): unknown {
  if (!string(data)) return undefined;
  try {
    return JSON.parse(data);
  } catch {
    return undefined;
  }
}

function changed(notice: MessageEvent<unknown>): ResourceUpdate<OverlayPrinter[]> | undefined {
  const printer = payload(notice);
  if (!validPrinter(printer)) return undefined;
  return {
    key: printer.id,
    apply: (list) =>
      list.some(({ id }) => id === printer.id)
        ? list.map((known) => (known.id === printer.id ? printer : known))
        : [...list, printer].sort((a, b) => a.name.localeCompare(b.name)),
  };
}

function removed(notice: MessageEvent<unknown>): ResourceUpdate<OverlayPrinter[]> | undefined {
  const value = payload(notice);
  if (!object(value)) return undefined;
  const { id } = value;
  if (!string(id) || !id) return undefined;
  return { key: id, apply: (list) => list.filter((known) => known.id !== id) };
}

const fleet: DataOwner = { ...printers, changes: { path: "events", events: {} } };

export const overlayPrinters: Resource<OverlayPrinter[]> = {
  owner: fleet,
  key: ["printers"],
  pollWhileDisconnected: 2_000,
  updates: { printer: changed, removed },
  async read(context) {
    const response = await request(context, "");
    const list: unknown = await response.json();
    if (!Array.isArray(list) || !list.every(validPrinter)) throw new Error("Missing workshop printers");
    return list;
  },
};

type TokenScope = { printer_id: string; label: string; video: boolean; fields: string[] };
export type OverlayToken = TokenScope & { id: string; expires_at: number; revoked: boolean };
export type Lifetime = 1 | 24 | 720 | 8760;
export type LinkRequest = TokenScope & { revision: string[]; lifetime_hours: Lifetime };
const tokenPath = "overlay-tokens";

export const overlayTokens: Resource<OverlayToken[]> = {
  owner: printers,
  key: [tokenPath],
  staleTime: 0,
  async read(context) {
    const response = await request(context, tokenPath);
    const { tokens } = await response.json();
    if (!Array.isArray(tokens)) throw new Error("Missing overlay tokens");
    return tokens;
  },
};

export function createLink(show: (token: string) => void): Mutation<LinkRequest, void> {
  return {
    owner: printers,
    record: () => overlayTokens.key,
    async write(draft, context) {
      const deliver = show;
      show = () => {};
      const response = await request(context, tokenPath, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(draft),
      });
      const result = await response.json().catch(() => null);
      if (response.status !== 201 || typeof result?.token !== "string" || !result.token) {
        throw new Error("Missing overlay link");
      }
      context.signal.throwIfAborted();
      // The write cache must not hold a bearer token. Pass it directly to this issuance.
      deliver(result.token);
    },
    effects: (_, __, cache) => cache.invalidate(overlayTokens.key),
  };
}

export const revokeToken: Mutation<string, void> = {
  owner: printers,
  record: () => overlayTokens.key,
  async write(id, context) {
    const response = await request(context, `${tokenPath}/${encodeURIComponent(id)}`, { method: "DELETE" });
    if (response.status !== 204) throw new Error("Could not confirm revocation");
  },
  effects: (_, __, cache) => cache.invalidate(overlayTokens.key),
};
