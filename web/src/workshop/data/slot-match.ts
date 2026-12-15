// Which of your spools could be the one a slot reports: the same material and a close color.
// Nothing here renders.

import { isSupport } from "../../material";

/** How far apart two colors may be, of the most they can be, and still be told alike. */
const CLOSE = 0.22;

const rgbOf = (hex: string | null | undefined): [number, number, number] | null => {
  const found = hex?.trim().match(/^#?([0-9a-f]{6})/i)?.[1];
  if (!found) return null;
  return [0, 2, 4].map((at) => Number.parseInt(found.slice(at, at + 2), 16)) as [number, number, number];
};

/** 0 for the same color to 1 for black against white; null when either has no color. */
export function colorDistance(a: string | null | undefined, b: string | null | undefined): number | null {
  const [x, y] = [rgbOf(a), rgbOf(b)];
  if (!x || !y) return null;
  return Math.hypot(x[0] - y[0], x[1] - y[1], x[2] - y[2]) / Math.hypot(255, 255, 255);
}

/** The first word of a material, so "PLA" and "PLA Matte" are alike and "PETG" is not "PLA". A
 * support's code is its own: "PLA-S" is not "PLA". */
export const family = (material: string | null | undefined) =>
  (material && isSupport(material) ? material.trim() : material?.trim().split(/[\s-]+/)[0])?.toUpperCase() ?? "";

export type Match = { sameMaterial: boolean; distance: number | null };

/** Whether a spool is the slot's material, when it reports one, and a close color, when both have one. */
export const matches = ({ sameMaterial, distance }: Match) => sameMaterial && (distance === null || distance <= CLOSE);

/** Matches first, the closest color first among them, then by name. */
export const bestFirst = (a: Match & { name: string }, b: Match & { name: string }) =>
  Number(matches(b)) - Number(matches(a)) || (a.distance ?? 2) - (b.distance ?? 2) || a.name.localeCompare(b.name);

/** Whether every word typed is somewhere in the spool's name, code or material. */
export function searched(query: string, ...fields: (string | null)[]): boolean {
  const text = fields.join(" ").toLowerCase();
  return query
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean)
    .every((word) => text.includes(word));
}
