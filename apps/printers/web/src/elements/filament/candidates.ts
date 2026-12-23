import type { Resource } from "@prism3d/shared/runtime";
import { isSupport } from "../../fleet-data/material";
import { filamentApi, filamentHeaders, record } from "./slot-inventory";

type Material = { material: string | null; color: string | null };
export type Stock = { code: string; name: string; grams: number; material: string | null; hex: string | null };
export type Candidate = Stock & { sameMaterial: boolean; distance: number | null };

export const candidatesKey = ["slot-assignment-spools"] as const;
export const candidatesResource: Resource<Stock[]> = {
  owner: filamentApi,
  key: candidatesKey,
  staleTime: 0,
  async read(context) {
    const response = await context.request("spools", { headers: filamentHeaders(context) });
    if (!response.ok) throw new Error(`Spool list read failed (${response.status})`);
    const groups = record(await response.json())?.["groups"];
    if (!Array.isArray(groups)) throw new TypeError("Invalid spool list");
    return groups.flatMap(readGroup);
  },
};

function optionalRecord(value: unknown) {
  if (value === null) return null;
  const result = record(value);
  if (!result) throw new TypeError("Invalid spool list entry");
  return result;
}

function text(value: unknown) {
  if (typeof value !== "string") throw new TypeError("Invalid spool list entry");
  return value;
}

function readGroup(value: unknown) {
  const group = record(value);
  if (!Array.isArray(group?.["spools"])) throw new TypeError("Invalid spool group");
  const filament = optionalRecord(group["filament"]);
  const name = filament ? [text(filament["brand"]), text(filament["name"])] : [];
  const material = filament ? text(filament["material"]) : null;
  return group["spools"].flatMap((spool: unknown) => readSpool(spool, name, material));
}

function readSpool(value: unknown, filament: readonly string[], material: string | null): Stock[] {
  const { code, color, place, remaining_grams: grams } = optionalRecord(value) ?? {};
  const kind = optionalRecord(place)?.["kind"];
  if (typeof grams !== "number" || !Number.isFinite(grams)) throw new TypeError("Invalid spool list weight");
  if (kind === "ams" || kind === "external" || grams <= 0) return [];
  const shade = optionalRecord(color);
  const hexes = shade?.["hexes"];
  const hex = shade?.["hex"] ?? (Array.isArray(hexes) ? hexes[0] : null);
  const name = [...filament, shade ? text(shade["name"]) : null].filter(Boolean).join(" ");
  return [
    {
      code: text(code),
      name: name || "Spool",
      grams: Math.round(grams),
      material,
      hex: hex == null ? null : text(hex),
    },
  ];
}

export function candidatesOf(stock: readonly Stock[], slot: Material): Candidate[] {
  const wanted = family(slot.material);
  return stock
    .map((spool) => {
      const actual = family(spool.material);
      return {
        ...spool,
        sameMaterial: actual !== "" && (wanted === "" || actual === wanted),
        distance: colorDistance(spool.hex, slot.color),
      };
    })
    .sort(bestFirst);
}

/** A support's code is its own: "PLA-S" is not "PLA". */
function family(material: string | null) {
  const name = material?.trim() ?? "";
  return (isSupport(name) ? name : (name.split(/[\s-]+/)[0] ?? "")).toUpperCase();
}

function rgbOf(hex: string | null): [number, number, number] | null {
  const found = hex?.trim().match(/^#?([0-9a-f]{6})/i)?.[1];
  if (!found) return null;
  return [channel(found, 0), channel(found, 2), channel(found, 4)];
}

function channel(hex: string, at: number) {
  return Number.parseInt(hex.slice(at, at + 2), 16);
}

/** 0 for the same color to 1 for black against white; null if either has no color. */
export function colorDistance(a: string | null, b: string | null) {
  const x = rgbOf(a);
  const y = rgbOf(b);
  return x && y ? Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]) / Math.hypot(255, 255, 255) : null;
}

export function matches({ sameMaterial, distance }: Candidate) {
  return sameMaterial && (distance === null || distance <= 0.22);
}

function bestFirst(a: Candidate, b: Candidate) {
  return (
    Number(matches(b)) - Number(matches(a)) || (a.distance ?? 2) - (b.distance ?? 2) || a.name.localeCompare(b.name)
  );
}

export function searched(query: string, spool: Pick<Candidate, "name" | "code">) {
  const text = `${spool.name} ${spool.code}`.toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .every((word) => text.includes(word));
}
