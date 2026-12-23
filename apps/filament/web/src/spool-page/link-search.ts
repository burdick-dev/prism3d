import { ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { getChosenLink, type Suggestion } from "../data/linking";
import { keys, resource } from "../data/query";
import { nameOf } from "../data/spool-names";
import type { Spool } from "../data/spools";
import { colorPicker } from "./color-picker";
import { spoolDialog } from "./dialog";
import { answer, editorRead } from "./editor-read";
import { problem } from "./markup";

class LinkSearch extends LitElement {
  static override properties = {
    spool: { attribute: false },
    onNext: { attribute: false },
    onClose: { attribute: false },
    color: { state: true },
    lookup: { state: true },
  };
  declare spool: Spool;
  declare onNext: (found: Suggestion) => void;
  declare onClose: () => void;
  declare private color: string | null;
  declare private lookup: string | null;
  private readonly selected = new ResourceController<Suggestion>(this);

  constructor() {
    super();
    this.color = null;
    this.lookup = null;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (!changes.has("lookup")) return;
    const color = this.lookup;
    const code = this.spool.code;
    this.selected.use(
      color ? runtimeFor(this.ownerDocument) : undefined,
      color
        ? resource([...keys.suggestion(code), color], async (context) =>
            answer(await getChosenLink(code, color, context)),
          )
        : undefined,
    );
  }

  protected override updated() {
    const reply = this.selected.value;
    if (this.lookup && reply?.status === "ready" && this.isConnected) this.onNext(reply.data);
  }

  protected override render() {
    const { spool, selected } = this;
    const { error } = editorRead(selected.value);
    const detail = [
      spool.filament ? `${spool.filament.brand} ${spool.filament.name}` : null,
      spool.color?.name ?? "Unknown color",
      "custom spool",
    ]
      .filter(Boolean)
      .join(" · ");
    const pending = this.lookup !== null && selected.value?.status !== "failed";
    return spoolDialog({
      title: `Link spool ${nameOf(spool)} to the catalog`,
      detail,
      className: "link-dialog",
      onClose: this.onClose,
      body: html`<form class="link-form filament-spool-detail-link-form" @submit=${this.submit} novalidate>
        <p class="spool-note filament-spool-detail-note">No catalog color matched this spool on its own. Find its filament, then choose its color.</p>
        ${colorPicker(this.color, this.pick)}
        <p class="spool-note filament-spool-detail-note">Next you choose, for each value that differs, whether to keep this spool’s or the catalog’s.</p>
        ${error ? problem(error) : nothing}
        <div class="spool-actions filament-spool-detail-actions">
          <button type="button" class="pill secondary filament-spool-detail-pill" @click=${this.onClose}>Cancel</button>
          <button type="submit" class="pill primary filament-spool-detail-pill" ?disabled=${!this.color || pending}>Next</button>
        </div>
      </form>`,
    });
  }

  private readonly pick = (color: string | null) => {
    this.lookup = null;
    this.color = color;
  };

  private readonly submit = (event: SubmitEvent) => {
    event.preventDefault();
    if (!this.color) return;
    if (this.lookup === this.color) this.selected.retry();
    else this.lookup = this.color;
  };
}

customElements.define("filament-detail-link-search", LinkSearch);

export function linkSearch(spool: Spool, onNext: (suggestion: Suggestion) => void, onClose: () => void) {
  return html`<filament-detail-link-search .spool=${spool} .onNext=${onNext} .onClose=${onClose}></filament-detail-link-search>`;
}
