import { html, LitElement, nothing, type PropertyValues } from "lit";
import type { RunCommand } from "./command";
import { changed, type TileView } from "./models";
import { caption } from "./panel-content";
import "./panel";

class ReadingTile extends LitElement {
  static override properties = {
    view: { attribute: false },
    run: { attribute: false },
    openedBy: { state: true },
    reached: { state: true },
  };

  declare view: TileView;
  declare run: RunCommand;
  declare private openedBy: HTMLButtonElement | null;
  declare private reached: boolean;
  private wasMoving = false;
  private expiry: ReturnType<typeof setTimeout> | undefined;

  constructor() {
    super();
    this.openedBy = null;
    this.reached = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  override disconnectedCallback() {
    this.clearReached();
    this.wasMoving = false;
    this.openedBy = null;
    super.disconnectedCallback();
  }

  protected override shouldUpdate(properties: PropertyValues<this>) {
    if (!this.hasUpdated || properties.size !== 1 || !properties.has("view")) return true;
    const previous = properties.get("view");
    const view = this.view;
    if (previous?.kind !== view.kind || changed(view.text, previous.text)) return true;
    if (view.kind !== "live" || previous.kind !== "live") return false;
    return (
      view.panel.savedTarget !== previous.panel.savedTarget ||
      (this.openedBy != null && changed(view.panel, previous.panel))
    );
  }

  protected override willUpdate() {
    if (this.view.kind !== "live") {
      this.openedBy = null;
      this.wasMoving = false;
      this.clearReached();
      return;
    }
    // A snapshot target cannot show that a local heater just reached its target.
    const caption = this.view.panel.savedTarget ? null : this.view.text.caption;
    if (this.wasMoving && caption?.at && !this.reached) {
      this.reached = true;
      this.expiry = setTimeout(() => this.clearReached(), 60_000);
    }
    if (!caption?.at) this.clearReached();
    this.wasMoving = caption?.tone === "heat" || caption?.tone === "cool";
  }

  protected override render() {
    const { kind, text } = this.view;
    const fan = text.unit === "%" ? " fan" : "";
    const label = html`<span class=${`printers-readings-tile-label${fan}${text.activeDot ? " active" : ""}`} title=${text.label}>${text.label}</span>`;
    if (kind === "last")
      return html`<p class="printers-readings-tile">
      ${label}<strong class="printers-readings-tile-value last"><span aria-hidden="true">—</span><span class="printers-readings-sr-only">No reading</span></strong>
      ${caption(text.caption?.text, text.caption?.tone)}
    </p>`;
    if (kind === "snapshot")
      return html`<p class="printers-readings-tile">
      ${label}<strong class="printers-readings-tile-value">${text.value}${text.unit}</strong>
      ${caption(text.caption?.text, text.caption?.tone)}
    </p>`;
    return this.liveTile(this.view, label);
  }

  private liveTile(view: Extract<TileView, { kind: "live" }>, label: ReturnType<typeof html>) {
    const { text, panel } = view;
    const fault = text.fault;
    const fan = text.unit === "%" ? " fan" : "";
    // The dot carries the visible state. Keep it in the accessible name without crowding out the target.
    const activity = text.activeDot
      ? html`<span class="printers-readings-sr-only">${text.caption || fault ? "active ·" : "active"}</span>`
      : nothing;
    const triggerClass = `printers-readings-tile${fan}${text.active ? " active" : ""}${fault ? ` fault ${fault.level}` : ""}`;
    return html`
      <button type="button" class=${triggerClass} aria-haspopup="dialog" aria-expanded=${this.openedBy != null} @click=${this.toggle}>
        ${label}
        ${text.activeDot ? html`<i class="printers-readings-active-dot" aria-hidden="true"></i>` : nothing}
        <strong class=${`printers-readings-tile-value${fan}`}>${text.value}${text.unit}</strong>
        ${activity}
        ${
          fault
            ? html`<small class="printers-readings-caption fault" title=${fault.title}><span class="printers-readings-caution" aria-hidden="true">!</span>${fault.title}</small>`
            : caption(
                this.reached ? `${text.caption?.text} ✓` : text.caption?.text,
                this.reached ? "reached" : text.caption?.tone,
                fan,
              )
        }
      </button>
      ${
        this.openedBy
          ? html`<printers-reading-panel .view=${panel} .opener=${this.openedBy} .run=${this.run}
        @printers-reading-panel-close=${this.close}></printers-reading-panel>`
          : nothing
      }
    `;
  }

  private toggle(event: Event) {
    if (!(event.currentTarget instanceof HTMLButtonElement)) return;
    this.openedBy = this.openedBy ? null : event.currentTarget;
  }

  private close() {
    this.openedBy = null;
  }

  private clearReached() {
    clearTimeout(this.expiry);
    this.expiry = undefined;
    this.reached = false;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    "printers-reading-tile": ReadingTile;
  }
}

customElements.define("printers-reading-tile", ReadingTile);
