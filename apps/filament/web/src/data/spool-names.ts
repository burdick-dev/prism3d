// How a spool is named, in one place: on a list by its color and code, and in a title, a confirm
// or a message by its code with its brand, filament and color. Nothing here renders.

/** A filament as a spool's own values name it. */
type Named = { brand: string; name: string } | null | undefined;

/**
 * "K7Q2M (Bambu Lab PLA Basic Aqua Blue)": a spool as a title, a confirm or a message names it,
 * after the word "spool". The parts the spool doesn't know are left out, and the parentheses too
 * when it knows none.
 */
export function spoolName(code: string, filament: Named, color: string | null | undefined): string {
  const known = [filament?.brand, filament?.name, color].filter(Boolean).join(" ");
  return known ? `${code} (${known})` : code;
}

/**
 * "K7Q2M (Bambu Lab PLA Basic Aqua Blue)" for one of your spools, by its own values; "K7Q2M (Ocean
 * Blue)" by what the seller called one whose filament is to be chosen.
 */
export const nameOf = (spool: {
  code: string;
  filament: Named;
  color: { name: string } | null;
  to_choose?: string | null;
}) => spoolName(spool.code, spool.filament, spool.color?.name ?? spool.to_choose);

/** "K7Q2M", "K7Q2M and B3XR9", "K7Q2M, B3XR9 and HT4WD". */
export function codesText(codes: string[]): string {
  const named = [...codes];
  const last = named.pop();
  return named.length ? `${named.join(", ")} and ${last}` : (last ?? "");
}

/** "spool K7Q2M (…)" or "spools K7Q2M and B3XR9 (…)": spools of one filament and color in a title. */
export const spoolsTitle = (codes: string[], filament: Named, color: string | null | undefined) =>
  `${codes.length > 1 ? "spools" : "spool"} ${spoolName(codesText(codes), filament, color)}`;

/** "Aqua Blue · K7Q2M": a spool on a list, as text where no markup fits, such as an option. */
export const listedText = (color: string | null | undefined, code: string) => `${color ?? "Unknown color"} · ${code}`;
