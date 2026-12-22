import type { DataOwner, RequestContext, Resource, ResourceKey } from "@prism3d/shared/runtime";

export type SpoolReading = {
  readonly code: string;
  readonly color: string | null;
  readonly grams: number;
  readonly startingGrams: number;
  readonly archived: boolean;
};

const spoolKey = (code: string) => ["spool", code] as const;

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function spoolNotices(event: MessageEvent): readonly ResourceKey[] {
  try {
    const notice: unknown = JSON.parse(String(event.data));
    if (!record(notice)) return [];
    const { ids } = notice;
    if (ids === undefined) return [["spool"]];
    if (Array.isArray(ids) && ids.every((id) => typeof id === "string")) return ids.map(spoolKey);
  } catch {
    // An invalid message is not a change notice.
  }
  return [];
}

const filament = {
  id: "filament",
  changes: { path: "events", events: { spools: spoolNotices } },
} satisfies DataOwner;

export class SpoolReadError extends Error {
  constructor(readonly status: number) {
    super(`Filament spool read failed (${status})`);
  }
}

function weight(value: unknown) {
  if (typeof value !== "number" || !Number.isFinite(value) || value < 0) throw new TypeError("Invalid spool weight");
  return value;
}

function colorName(color: unknown) {
  if (color === null) return null;
  if (!record(color) || typeof color["name"] !== "string") throw new TypeError("Invalid spool color");
  return color["name"];
}

function reading(answer: unknown, expectedCode: string): SpoolReading {
  if (!record(answer)) throw new TypeError("Invalid spool answer");
  const { code, color, remaining_grams, starting_grams, archived_at } = answer;
  if (code !== expectedCode) throw new TypeError("Filament replied with a different spool");
  if (archived_at !== null && typeof archived_at !== "string") throw new TypeError("Invalid spool archive state");
  return {
    code,
    color: colorName(color),
    grams: weight(remaining_grams),
    startingGrams: weight(starting_grams),
    archived: archived_at !== null,
  };
}

async function readSpool(code: string, { request, session }: RequestContext) {
  const headers = new Headers({ Accept: "application/json" });
  const { access } = session;
  if (access.role !== "guest") headers.set("X-Filament-If-Profile", access.profile);
  const response = await request(`spools/${encodeURIComponent(code)}`, { headers });
  if (response.status === 404) return null;
  if (!response.ok) throw new SpoolReadError(response.status);
  return reading(await response.json(), code);
}

export function spoolReading(code: string): Resource<SpoolReading | null> {
  return { owner: filament, key: spoolKey(code), read: (context) => readSpool(code, context) };
}
