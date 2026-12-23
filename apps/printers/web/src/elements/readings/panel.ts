import { html, LitElement, nothing } from "lit";
import { publication } from "../../fleet-data/publication";
import type { RunCommand } from "./command";
import "./duct";
import type { PanelView } from "./models";
import { heaterMessage, monitoringNotice, panelHeader, panelMore, panelRows, panelValue } from "./panel-content";
import { followAnchor } from "./placement";
import "./target";

const current = new WeakMap<Document, ReadingPanel>();
const sheet = "(max-width: 599.98px)";

class ReadingPanel extends LitElement {
  static override properties = {
    view: { attribute: false },
    opener: { attribute: false },
    run: { attribute: false },
    foldOpen: { state: true },
  };

  declare view: PanelView;
  declare opener: HTMLButtonElement;
  declare run: RunCommand;
  declare private foldOpen: boolean;
  private media: MediaQueryList | undefined;
  private stopPlacement: (() => void) | undefined;

  constructor() {
    super();
    this.foldOpen = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    current.get(this.ownerDocument)?.close(false);
    current.set(this.ownerDocument, this);
    this.ownerDocument.addEventListener("keydown", this.escape);
    this.ownerDocument.addEventListener("mousedown", this.outside);
    this.media = this.ownerDocument.defaultView?.matchMedia(sheet);
    this.media?.addEventListener("change", this.show);
  }

  override disconnectedCallback() {
    if (current.get(this.ownerDocument) === this) current.delete(this.ownerDocument);
    this.ownerDocument.removeEventListener("keydown", this.escape);
    this.ownerDocument.removeEventListener("mousedown", this.outside);
    this.media?.removeEventListener("change", this.show);
    this.stopPlacement?.();
    this.stopPlacement = undefined;
    this.dialog?.close();
    super.disconnectedCallback();
  }

  protected override firstUpdated() {
    this.show();
  }

  protected override render() {
    const { view, run } = this;
    const { title, badge, message, monitoring, printerId, history, unit } = view;
    return html`
      <dialog class="printers-readings-panel" aria-label=${title} tabindex="-1" @cancel=${this.cancel}>
        <div class="printers-readings-panel-body">
          ${panelHeader(title, badge, this.done)}
          ${panelValue(view)}
          ${message ? heaterMessage(message) : nothing}
          ${publication(this, "printers-history", {
            attributes: {
              "printer-id": printerId,
              series: history.series,
              name: history.name,
              unit,
            },
          })}
          ${monitoring ? monitoringNotice(monitoring, view.canEdit ? this.edit : undefined) : nothing}
          ${this.more(view, run)}
        </div>
      </dialog>
    `;
  }

  private get dialog() {
    return this.querySelector("dialog");
  }

  private more({ rows, duct, setter, value, unit }: PanelView, run: RunCommand) {
    if (!rows?.length && !duct && !setter) return nothing;
    const title = setter?.kind === "heater" ? "Details and Set temperature" : "Details";
    return panelMore(
      title,
      html`
      ${panelRows(rows)}
      ${duct ? html`<printers-reading-duct .configuration=${duct} .run=${run} .variant=${"toggle"}></printers-reading-duct>` : nothing}
      ${
        setter
          ? html`<printers-reading-target
              .options=${setter} .value=${value} .unit=${unit} .run=${run}
              .expanded=${this.foldOpen} @printers-reading-target-done=${this.done}
              @printers-reading-target-cancel=${this.fold}
            ></printers-reading-target>`
          : nothing
      }
    `,
      this.toggleFold,
    );
  }

  private toggleFold = (event: Event) => {
    if (event.currentTarget instanceof HTMLDetailsElement) this.foldOpen = event.currentTarget.open;
  };

  private fold = () => {
    const details = this.querySelector<HTMLDetailsElement>(".printers-readings-panel-more");
    if (details) details.open = false;
    this.foldOpen = false;
  };

  private show = () => {
    const dialog = this.dialog;
    if (!dialog || !this.isConnected) return;
    this.stopPlacement?.();
    this.stopPlacement = undefined;
    if (dialog.open) dialog.close();
    const modal = this.media?.matches === true;
    dialog.classList.toggle("printers-readings-panel-sheet", modal);
    dialog.classList.remove("printers-readings-panel-above");
    if (modal) dialog.showModal();
    else {
      dialog.setAttribute("open", "");
      this.stopPlacement = followAnchor(
        dialog,
        this.opener.parentElement ?? this.opener,
        "below",
        "printers-readings-panel-above",
      );
      dialog.focus({ preventScroll: true });
    }
  };

  private close(restoreFocus: boolean) {
    if (this.dialog?.open) this.dialog.close();
    this.dispatchEvent(new Event("printers-reading-panel-close"));
    if (restoreFocus) this.opener.focus({ preventScroll: true });
  }

  private done = () => this.close(true);

  private cancel = (event: Event) => {
    event.preventDefault();
    this.done();
  };

  private escape = (event: KeyboardEvent) => {
    if (event.key === "Escape" && current.get(this.ownerDocument) === this) this.cancel(event);
  };

  private outside = ({ target }: MouseEvent) => {
    if (!(target instanceof Node)) return;
    if (target === this.dialog || (!this.contains(target) && !this.opener.contains(target))) this.close(false);
  };

  private edit = () => {
    this.dispatchEvent(
      new CustomEvent("printers-readings-edit", {
        bubbles: true,
        composed: true,
        detail: { printerId: this.view.printerId },
      }),
    );
    this.close(false);
  };
}

declare global {
  interface HTMLElementTagNameMap {
    "printers-reading-panel": ReadingPanel;
  }
}

customElements.define("printers-reading-panel", ReadingPanel);
