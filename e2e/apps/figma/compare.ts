import spec from "../../../shared/web/figma-components.json" with { type: "json" };
import type { measure } from "./measure";

type Length = string | number;
interface Box {
  readonly width: Length;
  readonly height: Length;
  readonly fill: string | null;
  readonly stroke: string | null;
  readonly padding?: readonly Length[];
  readonly radius?: Length;
  readonly gap?: Length;
}
type Part =
  | Box
  | { readonly text: string | null; readonly fill: string | null }
  | { readonly stroke: string; readonly outline: number; readonly offset: number };

export const components: Readonly<Record<string, Record<string, Record<string, Part>>>> = spec.components;
const sizes: Readonly<Record<string, number>> = spec.sizes;
// Allow rounding and a one-pixel border on either side. Never apply to spacing.
const FIXED_TOLERANCE_PX = 2;

function px(value: Length) {
  if (typeof value === "number") return `${value}px`;
  const size = sizes[value];
  if (size === undefined) throw new Error(`Unknown Size variable: ${value}`);
  return `${size}px`;
}

function color(name: string | null) {
  return name === null ? "none" : `--${name.replaceAll("/", "-")}`;
}

function dimensions(part: Box) {
  return {
    ...(typeof part.width === "number" && { width: part.width }),
    ...(typeof part.height === "number" && { height: part.height }),
  };
}

function expected(part: Part): Record<string, string | number> {
  if ("text" in part) {
    const text = part.text ? { text: `--type-${part.text.toLowerCase().replaceAll(" ", "-")}` } : {};
    return { color: color(part.fill), ...text };
  }
  if ("outline" in part) return { ring: color(part.stroke), outline: px(part.outline), offset: px(part.offset) };
  return {
    fill: color(part.fill),
    stroke: color(part.stroke),
    ...(part.radius !== undefined && { radius: px(part.radius) }),
    ...(part.padding && { padding: part.padding.map(px).join(" ") }),
    ...(part.gap !== undefined && { gap: `${px(part.gap)} ${px(part.gap)}` }),
    ...dimensions(part),
  };
}

interface Difference {
  readonly property: string;
  readonly design: string | number;
  readonly actual: string | number | undefined;
}

// Font backends can disagree by a few 1/64px layout units even with unhinted text.
// Format only dimensions that already failed the full-precision comparison.
export function reportedValue(value: Difference["actual"]) {
  return typeof value === "number" ? Number(value.toFixed(1)) : value;
}

export function compare(part: Part, measured: NonNullable<Awaited<ReturnType<typeof measure>>>): Difference[] {
  const facts: Record<string, string | number | undefined> = measured;
  const differences: Difference[] = [];
  for (const [property, design] of Object.entries(expected(part))) {
    const actual = facts[property];
    if (typeof design === "number" && typeof actual === "number" && Math.abs(design - actual) <= FIXED_TOLERANCE_PX)
      continue;
    if (design !== actual) differences.push({ property, design, actual });
  }
  return differences;
}
