/** The value a scenario cannot go on without, or a failure that says what was missing. */
export function required<T>(value: T | undefined, what: string): T {
  if (value === undefined) throw new Error(`Expected ${what}, but there is none`);
  return value;
}
