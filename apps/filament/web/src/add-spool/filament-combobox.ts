import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, type LitElement, nothing } from "lit";
import { type Card, filtersFrom, type Page, searchFilaments } from "../data/catalog";
import { keys, readValue, resource } from "../data/query";
import { attribution } from "../frame";
import { materialName } from "../material";
import { uniqueId } from "../ui";
import type { Start } from "./custom-form";

type Options = {
  chosen: string;
  name: string | null;
  onStart: (start: Start) => void;
  offerBlank?: boolean;
  credit?: boolean;
  scope?: string;
};

/** Search only while this picker has typed input. Superseding a query releases its reader. */
export class FilamentCombobox {
  private readonly reader: ResourceController<Page>;
  private readonly id = uniqueId("add-filament");
  private query: string | null = null;
  private picked: string | null = null;
  private active = 0;

  constructor(private readonly host: LitElement) {
    this.reader = new ResourceController(host);
  }

  reset() {
    this.picked = null;
    this.search(null);
  }

  view(options: Options) {
    const { value, error } = readValue(this.reader.value);
    const matches = this.query?.trim() ? (value?.filaments.slice(0, 6) ?? (error ? [] : null)) : null;
    const open = Boolean(matches?.length);
    const activeId = open ? `${this.id}-${this.active}` : nothing;
    const label = this.query ?? (options.chosen ? (options.name ?? this.picked ?? "") : "");
    const scope = options.scope ?? "filament-add-spool";
    return html`<div class=${`${scope}-start-search`}>
      <div class=${`${scope}-field ${scope}-wide ${scope}-combo`}>
        <label class=${`${scope}-field-name`} for=${`${this.id}-input`}>Catalog filament</label>
        <input class=${`${scope}-input`} id=${`${this.id}-input`} role="combobox" aria-expanded=${open} aria-controls=${`${this.id}-list`}
          aria-autocomplete="list" aria-activedescendant=${activeId}
          placeholder="Search brands and filaments" .value=${label}
          @input=${(event: Event) => {
            if (event.target instanceof HTMLInputElement) this.search(event.target.value);
          }}
          @keydown=${(event: KeyboardEvent) => this.onKey(event, matches, options)}>
        <span class=${`${scope}-combo-arrow`} aria-hidden="true">▾</span>
      </div>
      ${open && matches ? this.results(matches, options, scope) : nothing}
      ${open && options.credit ? attribution(value?.attribution ?? null) : nothing}
      ${matches?.length === 0 ? noMatches(options) : nothing}
    </div>`;
  }

  private results(matches: readonly Card[], options: Options, scope: string) {
    return html`<div class=${`${scope}-start-results`} id=${`${this.id}-list`} role="listbox" aria-label="Catalog filaments">
      ${matches.map(
        (card, at) => html`<div class=${`${scope}-start-result`} role="option" id=${`${this.id}-${at}`} tabindex="-1"
        aria-selected=${at === this.active} @mousedown=${(event: Event) => event.preventDefault()}
        @click=${() => this.pick(card, options)}>
        ${card.brand} ${card.name} <small>${materialName(card.material)}</small>
      </div>`,
      )}
    </div>`;
  }

  private search(query: string | null) {
    if (query === this.query) return;
    this.query = query;
    this.active = 0;
    if (query?.trim()) {
      const search = `?${new URLSearchParams({ q: query })}`;
      this.reader.use(
        runtimeFor(this.host.ownerDocument),
        resource([...keys.catalog, "picker", search], (context) => searchFilaments(filtersFrom(search), 0, context)),
      );
    } else {
      this.reader.use(undefined, undefined);
    }
    this.host.requestUpdate();
  }

  private pick(card: Card, options: Options) {
    this.picked = `${card.brand} ${card.name}`;
    this.search(null);
    options.onStart({ kind: "filament", id: card.id });
  }

  private onKey(event: KeyboardEvent, matches: readonly Card[] | null, options: Options) {
    const count = matches?.length ?? 0;
    if (event.key === "Enter") {
      event.preventDefault();
      const card = matches?.[this.active];
      if (card) this.pick(card, options);
    } else if (event.key === "Escape") {
      this.search(null);
    } else if (count && (event.key === "ArrowDown" || event.key === "ArrowUp")) {
      event.preventDefault();
      this.active = (this.active + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
      this.host.requestUpdate();
    }
  }
}

function noMatches({ offerBlank = true, onStart }: Options) {
  return html`<p class="hint" role="status" aria-label="No catalog filament matches">
    No catalog filament matches.
    ${offerBlank ? html`<button type="button" class="text-link" @click=${() => onStart({ kind: "blank" })}>Start blank</button>` : nothing}
  </p>`;
}
