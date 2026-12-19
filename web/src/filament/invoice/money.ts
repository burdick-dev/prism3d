// Sharing a line's total among its spools as the filament service does (ADR 0026, #361): a bundle's
// free spools share it too.

/** `value`'s size as a whole number of `scale`ths, exactly as the service wrote it. */
function decimal(value: number): { units: bigint; scale: bigint } {
  // Plain digits, as `toString` writes 1e21 and up, and 1e-7 and down, with an exponent.
  const plain = Math.abs(value).toLocaleString("en-US", { useGrouping: false, maximumFractionDigits: 20 });
  const [whole, fraction = ""] = plain.split(".");
  return { units: BigInt(whole + fraction), scale: 10n ** BigInt(fraction.length) };
}

/**
 * The line's total shared evenly among `spools`, to the cent, half a cent rounding away from zero,
 * as the service does. It is worked in whole numbers, since floats keep 4.27 / 2 just under 2.135.
 */
export function shared(total: number, spools: number): number {
  const { units, scale } = decimal(total);
  const divisor = scale * BigInt(spools);
  const cents = (2n * units * 100n + divisor) / (2n * divisor);
  // Read once as a decimal, so a total past 2^53 cents neither overflows nor drops its cents.
  return Math.sign(total) * Number(`${cents / 100n}.${String(cents % 100n).padStart(2, "0")}`);
}
