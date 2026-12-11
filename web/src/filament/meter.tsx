import { fullness } from "./data/format";

/**
 * How much of a spool is left, as a bar. The weight beside it says the amount, so the bar is not
 * announced. Below a quarter it shows in danger.
 */
export function Meter({ remaining, starting, low }: { remaining: number; starting: number; low: boolean }) {
  return (
    <span className="meter" aria-hidden="true">
      <span className={low ? "level low" : "level"} style={{ width: `${fullness(remaining, starting) * 100}%` }} />
    </span>
  );
}
