import { keys, resource } from "./data/query";
import { newer } from "./data/spool-order";
import { getSpool } from "./data/spools";

export { SpoolReadError } from "./data/errors";

export type SpoolReading = {
  readonly code: string;
  readonly color: string | null;
  readonly grams: number;
  readonly startingGrams: number;
  readonly archived: boolean;
};

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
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

export function stockReading(answer: unknown): SpoolReading | null {
  try {
    if (!record(answer)) return null;
    const { code, color, remaining_grams, starting_grams, archived_at } = answer;
    if (typeof code !== "string" || (archived_at !== null && typeof archived_at !== "string")) return null;
    return {
      code,
      color: colorName(color),
      grams: weight(remaining_grams),
      startingGrams: weight(starting_grams),
      archived: archived_at !== null,
    };
  } catch {
    return null;
  }
}

/** Weight, detail, drying and printer placements share this one answer. */
export function spoolResource(code: string) {
  return resource(keys.spool(code), (context) => getSpool(code, context), { reconcile: newer });
}
