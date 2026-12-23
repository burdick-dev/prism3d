/** Where a card sits: its column, from 0, and its top, in pixels from the top of the list. */
export type Slot = { column: number; top: number };

/** Place each item under the shortest column, with ties resolved in reading order. */
export function pack(heights: readonly number[], columns: number, gap: number): Slot[] {
  const bottoms = Array.from({ length: Math.max(1, columns) }, () => 0);
  return heights.map((height) => {
    const column = bottoms.indexOf(Math.min(...bottoms));
    const top = bottoms[column] ?? 0;
    bottoms[column] = top + height + gap;
    return { column, top };
  });
}
