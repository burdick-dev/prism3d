/** A help page after conversion: what the app's Help and the site both display (ADR 0030). */
export interface HelpPage {
  readonly id: string;
  readonly title: string;
  /** The body without the title. Help and site links carry `data-help` or `data-site` and no address. */
  readonly html: string;
  readonly sections: readonly HelpSection[];
  /** The body as plain text, for search. */
  readonly text: string;
  readonly links: readonly HelpLink[];
  /** Image paths relative to the page's folder. */
  readonly images: readonly string[];
}

export interface HelpSection {
  readonly depth: 2 | 3;
  readonly anchor: string;
  readonly title: string;
}

/** A link to another help page, decided where it is shown. */
export interface HelpLink {
  readonly id: string;
  readonly section: string | null;
  readonly line: number;
}

export type PageProblem = { readonly line: number } & (
  | { readonly code: "front-matter" }
  | { readonly code: "not-allowed"; readonly node: string }
  | { readonly code: "heading-depth"; readonly depth: number }
  | { readonly code: "duplicate-section"; readonly anchor: string }
  | { readonly code: "heading-text" }
  | { readonly code: "code-language" }
  | { readonly code: "callout" }
  | { readonly code: "nested-list" }
  | { readonly code: "link"; readonly url: string }
  | { readonly code: "repository-link"; readonly url: string }
  | { readonly code: "image-path"; readonly url: string }
  | { readonly code: "image-text" }
  | { readonly code: "image-inline" }
);

export type Conversion =
  | { readonly ok: true; readonly page: HelpPage }
  | { readonly ok: false; readonly problems: readonly PageProblem[] };

const name = "[a-z][a-z0-9]*(?:-[a-z0-9]+)*";
/** An app's manifest ID, a dot and a name. */
export const helpId = new RegExp(`^${name}\\.${name}$`);

/** Relative to the page's own published folder, never an address or a parent directory. */
export const imageFile = /^(?:[a-z0-9_-]+\/)*[a-z0-9_-]+\.(?:png|jpg|webp|svg)$/i;
