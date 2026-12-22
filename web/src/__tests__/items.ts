function missing(index: number, length: number): Error {
  return new Error(`No item at index ${index}: the list has ${length}.`);
}

/** The item at `index`. Throws, and so fails the test, when the list is too short. */
export function nth<T>(items: ArrayLike<T>, index: number): T {
  const item = items[index];
  if (item === undefined) throw missing(index, items.length);
  return item;
}

/** The first `count` items as a tuple to destructure. Throws when the list is shorter. */
export function firstItems<T>(items: readonly T[], count: 1): [T];
export function firstItems<T>(items: readonly T[], count: 2): [T, T];
export function firstItems<T>(items: readonly T[], count: 3): [T, T, T];
export function firstItems<T>(items: readonly T[], count: number): T[] {
  if (items.length < count) throw missing(count - 1, items.length);
  return items.slice(0, count);
}
