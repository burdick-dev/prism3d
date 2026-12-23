// A spool's Recent prints as the filament service answers them (#12), and how each reads (Figma
// 261:2730). Nothing here renders.

import { shortDay } from "./drying";

export type PrintState = "printing" | "finished" | "failed" | "stopped" | "ended";

/** One print a spool fed. `grams` is what came off the spool so far; null when not measured. */
export type SpoolPrint = {
  job_id: string;
  name: string | null;
  printer: string | null;
  /** When it ended, or when it started while it is printing. */
  at: string;
  state: PrintState;
  /** How far it got, 0 to 1, when the printer said. */
  progress: number | null;
  grams: number | null;
};

const sameDay = (a: Date, b: Date) =>
  a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

/** "today", or "Dec 10", in the person's own time zone. */
function when(iso: string, now: Date): string {
  return sameDay(new Date(iso), now) ? "today" : shortDay(iso);
}

const percent = (progress: number | null) => (progress === null ? "" : ` at ${Math.round(progress * 100)}%`);

/** How it went, after the date: "printing", "failed at 40%", or nothing for a finished print. */
function how(print: SpoolPrint): string | null {
  switch (print.state) {
    case "printing":
      return print.grams === null ? "printing · counted when it finishes" : "printing";
    case "failed":
    case "stopped":
      return `${print.state}${percent(print.progress)}`;
    default:
      return null;
  }
}

/**
 * "H2D Workshop · today · failed at 40%" on a laptop; a phone leaves out the printer and starts
 * with a capital: "Today · printing".
 */
export function printSubtitle(print: SpoolPrint, narrow: boolean, now = new Date()): string {
  const date = when(print.at, now);
  const parts = narrow ? [date.charAt(0).toUpperCase() + date.slice(1)] : [print.printer ?? "A printer", date];
  const went = how(print);
  if (went) parts.push(went);
  return parts.join(" · ");
}

/**
 * What came off the spool: "42 g so far" while printing ("42 g" on a phone), "118 g" once ended.
 * `measured` is false for "—" while a spool without a percent prints, and for "Not measured" after.
 */
export function printGrams(print: SpoolPrint, narrow: boolean): { text: string; measured: boolean } {
  if (print.grams === null) return { text: print.state === "printing" ? "—" : "Not measured", measured: false };
  const grams = `${Math.round(print.grams).toLocaleString("en")} g`;
  return { text: print.state === "printing" && !narrow ? `${grams} so far` : grams, measured: true };
}

/** The print's name, or what stands for it when the printer gave none. */
export const printName = (print: SpoolPrint) => print.name ?? "A print";
