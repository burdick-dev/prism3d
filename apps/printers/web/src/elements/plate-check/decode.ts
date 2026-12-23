import type { Area, Calibration, Point, Preview, Reference, Result } from "./model";

function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function coordinate(value: unknown): value is number {
  return typeof value === "number" && value >= 0 && value <= 1;
}

function point(value: unknown): Point | undefined {
  if (!Array.isArray(value) || value.length !== 2) return;
  const [x, y]: unknown[] = value;
  if (coordinate(x) && coordinate(y)) return [x, y];
  return undefined;
}

function outline(value: unknown): Area | null | undefined {
  if (value === null) return null;
  if (!Array.isArray(value) || value.length !== 4) return;
  const [a, b, c, d] = value.map(point);
  if (a && b && c && d) return [a, b, c, d];
  return undefined;
}

function jpeg(value: unknown): value is string {
  return typeof value === "string" && value.startsWith("data:image/jpeg;base64,");
}

function reference(value: unknown): Reference | undefined {
  if (!isRecord(value)) return;
  const { id, name, image } = value;
  if (typeof id === "string" && typeof name === "string" && jpeg(image)) return { id, name, image };
  return undefined;
}

export function calibration(value: unknown): Calibration | undefined {
  if (!isRecord(value)) return;
  const { name, revision, trigger, pre_print_enabled } = value;
  if (typeof name !== "string" || typeof revision !== "string" || typeof pre_print_enabled !== "boolean") return;
  if (trigger !== null && trigger !== "review" && trigger !== "preparation") return;
  const area = outline(value["area"]);
  const rawReferences = value["references"];
  if (area === undefined || !Array.isArray(rawReferences)) return;
  const references: Reference[] = [];
  for (const value of rawReferences) {
    const decoded = reference(value);
    if (!decoded) return undefined;
    references.push(decoded);
  }
  return { name, revision, trigger, pre_print_enabled, area, references };
}

export function preview(value: unknown): Preview | undefined {
  if (!isRecord(value)) return;
  const { image, token } = value;
  if (jpeg(image) && typeof token === "string") return { image, token };
  return undefined;
}

function isVerdict(value: unknown): value is Result["verdict"] {
  return (
    value === "change" || value === "match" || value === "lighting" || value === "alignment" || value === "proportions"
  );
}

function isCell(value: unknown): value is number {
  return typeof value === "number" && Number.isInteger(value) && value >= 0 && value < 160 * 100;
}

export function comparison(value: unknown): Result | undefined {
  if (!isRecord(value)) return;
  const { image, verdict, reference_id, ratio, marks } = value;
  if (!jpeg(image) || !isVerdict(verdict) || (reference_id !== null && typeof reference_id !== "string")) return;
  if (ratio !== null && !coordinate(ratio)) return;
  if (!Array.isArray(marks) || !marks.every(isCell)) return;
  return { image, verdict, reference_id, ratio, marks };
}
