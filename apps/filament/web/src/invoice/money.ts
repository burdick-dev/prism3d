/** The absolute amount as a whole number of `scale`ths. */
function decimal(value: number): { units: bigint; scale: bigint } {
  const plain = Math.abs(value).toLocaleString("en-US", { useGrouping: false, maximumFractionDigits: 20 });
  const [whole, fraction = ""] = plain.split(".");
  return { units: BigInt(whole + fraction), scale: 10n ** BigInt(fraction.length) };
}

/** Split a line total to the cent, rounding half away from zero, as the service does. */
export function shared(total: number, spools: number): number {
  const { units, scale } = decimal(total);
  const divisor = scale * BigInt(spools);
  const cents = (2n * units * 100n + divisor) / (2n * divisor);
  // Convert back once so large totals neither overflow nor lose cents before division.
  return Math.sign(total) * Number(`${cents / 100n}.${String(cents % 100n).padStart(2, "0")}`);
}
