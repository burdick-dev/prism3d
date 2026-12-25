import type { HelpPage } from "./page.ts";

export const helpIndexFile = "help/index.json";
export type HelpIndexEntry = Pick<HelpPage, "id" | "title" | "text">;

function matches(value: unknown, id: string | undefined): value is HelpIndexEntry {
  if (!value || typeof value !== "object") return false;
  const entry: Partial<Record<keyof HelpIndexEntry, unknown>> = value;
  return entry.id === id && typeof entry.title === "string" && !!entry.title.trim() && typeof entry.text === "string";
}

/** An index must describe exactly the pages named by its release manifest, in order. */
export function isHelpIndex(value: unknown, ids: readonly string[]): value is readonly HelpIndexEntry[] {
  return Array.isArray(value) && value.length === ids.length && value.every((item, i) => matches(item, ids[i]));
}

/** Keep relative image references valid even when the source document moves. */
export function helpPageFile(id: string) {
  return `help/${id}/index.html`;
}

/** Release-relative metadata. Only the owning build supplies the article text. */
export interface HelpPublication {
  readonly settingsHelp?: Readonly<Record<string, string>>;
  readonly index: string;
  readonly ids: readonly string[];
  readonly label: string;
}
