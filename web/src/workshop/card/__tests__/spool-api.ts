/** Filament's record response, independent of the printer-slot match. */
export function stock(code: string, grams: number, color: string | null) {
  return {
    body: {
      code,
      color: color === null ? null : { name: color },
      remaining_grams: grams,
      starting_grams: 1000,
      archived_at: null,
    },
  };
}
