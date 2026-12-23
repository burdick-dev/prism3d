/** The service's per-line limit. A bundle draws one row for every spool. */
export const MAX_SPOOLS = 9_999;

export function countFrom(text: string): number | null {
  const value = Number(text);
  return Number.isSafeInteger(value) && value >= 1 ? value : null;
}

export function spoolsUpTo(pack: number, quantity: number): number | null {
  const spools = pack * quantity;
  return spools >= 1 && spools <= MAX_SPOOLS ? spools : null;
}

export function quantityDraft(pack: string, quantity: string) {
  const size = countFrom(pack);
  const number = countFrom(quantity);
  if (size === null || number === null || spoolsUpTo(size, number) === null) return null;
  return { pack: size, quantity: number };
}
