import type { Bytes } from "./api";

const GIB = 1n << 30n;
// Storage persists quotas and policy thresholds as signed 64-bit counts.
const MAX_COUNT = (1n << 63n) - 1n;
const SECONDS_PER_DAY = 86_400n;

/** One byte is exactly 5^30 / 10^30 GiB. Never round an existing value for editing. */
export function gibInput(value: Bytes | null) {
  if (value === null) return "";
  const count = BigInt(value);
  const fraction = ((count % GIB) * 5n ** 30n).toString().padStart(30, "0").replace(/0+$/, "");
  return `${count / GIB}${fraction ? `.${fraction}` : ""}`;
}

export function parseGib(value: string): Bytes | undefined {
  if (!/^\d{1,10}(\.\d{1,30})?$/.test(value)) return;
  const [whole, fraction = ""] = value.split(".");
  const scaled = BigInt(`${whole}${fraction}`) * GIB;
  const divisor = 10n ** BigInt(fraction.length);
  if (scaled % divisor || scaled / divisor > MAX_COUNT) return;
  return String(scaled / divisor);
}

export function gib(value: Bytes) {
  const count = BigInt(value);
  if (count > 0n && count * 100n < GIB) return "<0.01 GiB";
  return `${Number((count * 100n) / GIB) / 100} GiB`;
}

export function ageInput(seconds: string) {
  if (seconds.includes(".") || BigInt(seconds) % SECONDS_PER_DAY) return { unit: "seconds", amount: seconds };
  return { unit: "days", amount: String(BigInt(seconds) / SECONDS_PER_DAY) };
}

export function parseAge(value: string, seconds: boolean) {
  if (!/^\d{1,10}(\.\d{1,9})?$/.test(value)) return;
  const result = seconds ? value : String(Number(value) * Number(SECONDS_PER_DAY));
  if (!seconds && !/^\d+$/.test(value)) return;
  const [whole, fractional = ""] = result.split(".");
  if (BigInt(`${whole}${fractional.padEnd(9, "0")}`) > MAX_COUNT) return;
  return result;
}
