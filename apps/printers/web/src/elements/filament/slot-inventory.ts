import type { DataOwner, RequestContext, Resource, ResourceKey } from "@prism3d/shared/runtime";
import type { Slot } from "../../fleet-data/printers";

export type SlotUnit = { name?: string; id?: number | undefined };
export type SlotPlace = { code: string; name: string; position: number | null; placementReview: string | null };
export type HeldSpool = {
  code: string;
  color: string | null;
  material: string | null;
  hex: string | null;
  grams: number;
};
export type InventoryAnswer = { place: SlotPlace | null; spool: HeldSpool | null };

export const slotInventoryKey = ["printer-slot"] as const;
const holderKey = [...slotInventoryKey, "holder"] as const;

export const filamentApi: DataOwner = { id: "filament" };

// The lookup is against Filament's published HTTP contract. Share its stream with any displayed
// spool; the spool publication uses the same `spool` resource keys for these notices.
const watchedFilamentApi: DataOwner = {
  ...filamentApi,
  changes: {
    path: "events",
    events: {
      places: (notice) => (noticeRecord(notice) ? [holderKey] : []),
      "printer-slots": (notice) => (noticeRecord(notice) ? [slotInventoryKey] : []),
      spools: spoolChanges,
    },
  },
};

function spoolChanges(notice: MessageEvent): readonly ResourceKey[] {
  const body = noticeRecord(notice);
  if (!body) return [];
  const { ids } = body;
  if (ids === undefined) return [holderKey, ["spool"]];
  if (Array.isArray(ids) && ids.every((id) => typeof id === "string")) {
    return [holderKey, ...ids.map((id: string) => ["spool", id])];
  }
  return [];
}

function noticeRecord(notice: MessageEvent) {
  try {
    return record(JSON.parse(String(notice.data)));
  } catch {
    return null;
  }
}

export function record(value: unknown): Record<string, unknown> | null {
  return isRecord(value) ? value : null;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

export function filamentHeaders({ session }: RequestContext) {
  const headers = new Headers({ Accept: "application/json" });
  if (session.access.role !== "guest") headers.set("X-Filament-If-Profile", session.access.profile);
  return headers;
}

function placeOf(value: unknown, review: unknown): SlotPlace | null {
  if (value == null) return null;
  const { code, name, position } = record(value) ?? {};
  if (typeof code !== "string" || typeof name !== "string" || !(position === null || typeof position === "number")) {
    throw new TypeError("Invalid printer slot place");
  }
  return { code, name, position, placementReview: placementReviewOf(review) };
}

// This is an opaque proof for just this read, not a source of slot identity.
function placementReviewOf(value: unknown): string | null {
  return typeof value === "string" && /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i.test(value) ? value : null;
}

function nullableText(value: unknown) {
  if (value == null) return null;
  if (typeof value !== "string") throw new TypeError("Invalid printer slot spool");
  return value;
}

function spoolOf(value: unknown): HeldSpool | null {
  if (value == null) return null;
  const { code, color_name, material, hex, remaining_weight_grams: grams } = record(value) ?? {};
  if (typeof code !== "string" || !code || typeof grams !== "number" || !Number.isFinite(grams) || grams < 0) {
    throw new TypeError("Invalid printer slot spool");
  }
  return { code, color: nullableText(color_name), material: nullableText(material), hex: nullableText(hex), grams };
}

/** Manual holders keep their one read while visible. Sensor slots read only on opening. */
const unknownSlot: Resource<InventoryAnswer> = {
  owner: filamentApi,
  key: [...slotInventoryKey, "unaddressed"],
  // No request, but observing this value keeps permission changes visible even for loose slots.
  read: async () => ({ place: null, spool: null }),
};

export function inventoryFor(slot: Slot, printerId: string, unit: SlotUnit): Resource<InventoryAnswer> {
  const asked = askedOf(slot, printerId, unit);
  if (!asked) return unknownSlot;
  return {
    owner: watchedFilamentApi,
    key: slot.unreported ? [...holderKey, asked] : [...slotInventoryKey, "sensor", asked],
    staleTime: 0,
    ...(slot.unreported ? { pollWhileDisconnected: 30_000 } : {}),
    async read(context) {
      const response = await context.request(`printer-slot?${asked}`, { headers: filamentHeaders(context) });
      if (!response.ok) throw new Error(`Printer slot read failed (${response.status})`);
      const body = record(await response.json());
      if (!body || !Object.hasOwn(body, "place")) throw new TypeError("Invalid printer slot answer");
      return {
        place: placeOf(body["place"], body["placement_review"]),
        spool: spoolOf(body[slot.tag ? "spool" : "placed"]),
      };
    },
  };
}

function askedOf(slot: Slot, printerId: string, unit: SlotUnit) {
  const params = new URLSearchParams({ printer: printerId });
  if (slot.tag) {
    params.set("tag_kind", slot.tag.kind);
    params.set("tag", slot.tag.value);
  }
  if (!slot.external && unit.id != null) {
    params.set("unit_id", String(unit.id));
    params.set("slot", String(slot.index));
  }
  if (slot.external && slot.holder) params.set("holder", slot.holder);
  return params.size > 1 ? params.toString() : null;
}

/** Open Filament's existing form with the details the printer supplied. */
export function addFromSlotHref(slot: Slot, printerId: string, unit: SlotUnit) {
  const params = new URLSearchParams({ printer: printerId, slot: String(slot.index) });
  if (unit.name) params.set("unit", unit.name);
  if (unit.id != null) params.set("unit_id", String(unit.id));
  if (slot.external) params.set("external", "1");
  if (slot.holder) params.set("holder", slot.holder);
  if (slot.tag) {
    params.set("tag_kind", slot.tag.kind);
    params.set("tag", slot.tag.value);
  }
  const brand = slot.filament?.brand ?? (slot.tag?.kind === "bambu_rfid" ? "Bambu Lab" : null);
  if (brand) params.set("brand", brand);
  if (slot.filament?.name) params.set("product", slot.filament.name);
  if (slot.material) params.set("material", slot.material);
  if (slot.color) params.set("color", slot.color);
  if (slot.remaining != null) params.set("remaining", String(Math.round(slot.remaining)));
  return `/filament/spools/new?${params}`;
}
