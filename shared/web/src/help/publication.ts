import type { HelpPage } from "./page.ts";

export const helpIndexFile = "help/index.json";
export type HelpIndexEntry = Pick<HelpPage, "id" | "title" | "text">;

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
