import { type Access, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type PropertyValues } from "lit";
import { guard } from "lit/directives/guard.js";
import { keyed } from "lit/directives/keyed.js";
import { canOperate } from "../../fleet-data/access";
import type { CameraCardMode, CameraPlayback } from "../../fleet-data/camera-fleet";
import { noDetails } from "../../fleet-data/details";
import { doorRaised, printerMessages } from "../../fleet-data/errors";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { type Printer, reach } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { publication } from "../../fleet-data/publication";
import { printersResource } from "../../fleet-data/resources";
import type { FleetLayout } from "../../settings/preferences";
import { cameraHeader, cameraReturn, cardCamera } from "./camera-view";
import { accessMessage, cardHeader, type CardMenuView, menu } from "./card-menu";
import { cardFacts } from "./facts";
import { cloudJob, prusaSources } from "./prusa-summary";
import { cardControls, cardFilament, cardReadings, prusaDetails, prusaSnapshot } from "./sections";
import "./card.css";

let instances = 0;
const guest: Access = { role: "guest" };

type Controls = HTMLElement & { confirmRemove: (opener?: HTMLElement) => void };
type CardView = { row: FleetPrinter; local: Printer | undefined; access: Access; operable: boolean };

function controls(value: Element | null): value is Controls {
  return value instanceof HTMLElement && "confirmRemove" in value && typeof value.confirmRemove === "function";
}

class PrintersCard extends LitElement {
  static override properties = {
    printerId: { attribute: "printer-id" },
    printer: { attribute: false },
    link: { attribute: false },
    access: { attribute: false },
    cloudAvailable: { attribute: false },
    mode: { attribute: false },
    layout: { attribute: false },
    expanded: { attribute: false },
    cameraOpen: { attribute: false },
    playback: { attribute: false },
    interval: { attribute: false },
    maxFps: { attribute: false },
    printTotal: { attribute: false },
  };
  declare printerId: string | undefined;
  declare printer: FleetPrinter | undefined;
  declare link: PrusaLink | undefined;
  declare access: Access | undefined;
  declare cloudAvailable: boolean;
  declare mode: CameraCardMode;
  declare layout: FleetLayout;
  declare expanded: boolean;
  declare cameraOpen: boolean;
  declare playback: CameraPlayback;
  declare interval: number;
  declare maxFps: number | null;
  declare printTotal: string | undefined;
  private readonly readingsId = `printers-readings-${++instances}`;
  private readonly record = new ResourceController<Printer[]>(this);
  private menuOpen = false;
  private noticesOpen = false;
  private privateEditor: "edit" | "remove" | undefined;

  constructor() {
    super();
    this.cloudAvailable = false;
    this.mode = "card";
    this.layout = "cards";
    this.expanded = true;
    this.cameraOpen = false;
    this.playback = "live";
    this.interval = 10;
    this.maxFps = 0;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: PropertyValues<this>) {
    if (changes.has("printerId") || changes.has("printer")) {
      const before = changes.get("printer");
      if (!before || before.id !== this.printer?.id) this.privateEditor = undefined;
      if (changes.has("printerId") || !before !== !this.printer) {
        this.record.use(runtimeFor(this.ownerDocument), this.printerId && !this.printer ? printersResource : undefined);
      }
    }
  }

  private get row() {
    if (this.printer) return this.printer;
    const read = this.record.value;
    if (read?.status === "ready" || read?.status === "failed")
      return read.data?.find(({ id }) => id === this.printerId);
    return undefined;
  }

  private event(name: string, detail: object) {
    this.dispatchEvent(new CustomEvent(name, { detail, composed: true, bubbles: true }));
  }

  private cameraAction = (action: "toggle" | "return") => {
    const row = this.row;
    if (row) this.event("printers-camera-action", { printerId: row.id, action });
  };

  private openEditor = (mode: "edit" | "link", id: string) => {
    this.event("printer-editor-open", { mode, id });
  };

  private editReading = (event: Event) => {
    const id = event instanceof CustomEvent ? event.detail?.printerId : undefined;
    if (typeof id === "string") this.openEditor("edit", id);
  };

  private setMenu = (open: boolean, focus = false) => {
    this.menuOpen = open;
    if (focus) this.querySelector<HTMLButtonElement>("[data-card-menu]")?.focus();
    this.requestUpdate();
  };

  private removeLocal = () => {
    const part = this.querySelector("printers-controls");
    const opener = this.querySelector<HTMLElement>("[data-card-menu]");
    if (controls(part)) part.confirmRemove(opener ?? undefined);
  };

  private setPrivate = (mode: "edit" | "remove" | undefined) => {
    this.privateEditor = mode;
    this.requestUpdate();
  };

  private toggleNotices = () => {
    this.noticesOpen = !this.noticesOpen;
    void this.requestUpdate();
    void this.updateComplete.then(() => {
      this.querySelector<HTMLElement>(
        this.noticesOpen ? ".printers-card-notices-panel" : "[data-notices-trigger]",
      )?.focus();
    });
  };

  protected override render() {
    const row = this.row;
    if (!row) return this.record.value?.status === "loading" ? html`<p role="status">Loading printer…</p>` : nothing;
    const local = this.link?.local ?? ("snapshot" in row ? undefined : row);
    const access = this.access ?? runtimeFor(this.ownerDocument).session?.access ?? guest;
    const operable = !!local && !("snapshot" in row) && canOperate(access, local);
    if (this.layout === "cameras" && this.mode !== "card")
      return cardCamera(this, row, this.link, this.cameraOptions(), local, operable);
    return this.fullCard({ row, local, access, operable });
  }

  private fullCard(view: CardView) {
    const { row, local, access, operable } = view;
    const admin = access.role === "admin";
    const tone = "snapshot" in row ? row.reading.tone : reach(row);
    return html`<article class="card printers-card-box ${tone}" aria-label=${row.name}
      @printers-readings-edit=${this.editReading} @printers-prusa-close=${() => this.setPrivate(undefined)}>
      ${this.header(row, local, admin)}
      ${prusaSources(this.link)}
      ${this.cameraOpen && row.camera ? cardCamera(this, row, this.link, this.cameraOptions(), local, operable) : nothing}
      ${prusaSnapshot(this, row, this.link)}
      ${this.machineState(view)}
      ${this.job(row, local, operable)}
      <div id=${this.readingsId} class="printers-card-readings" ?hidden=${!this.expanded}>
        ${this.expanded ? this.readings(row, local, admin, operable) : nothing}
      </div>
      ${local ? cardControls(this, local, operable) : nothing}
      ${"snapshot" in row ? prusaDetails(this, row, this.link, this.expanded) : nothing}
      ${this.privateDialog(row)}
    </article>`;
  }

  private machineState({ row, local, access, operable }: CardView) {
    if (!local) return nothing;
    return html`${!("snapshot" in row) && reach(local) !== "offline" ? this.facts(local) : nothing}
      ${accessMessage(local, access.role === "admin" ? () => this.openEditor("edit", local.id) : undefined)}
      ${!operable && access.role === "member" ? viewOnly(access, local) : nothing}`;
  }

  private header(row: FleetPrinter, local: Printer | undefined, admin: boolean) {
    const view: CardMenuView = {
      row,
      local,
      link: this.link,
      cloudAvailable: this.cloudAvailable,
      admin,
      open: this.menuOpen,
      setOpen: this.setMenu,
      editor: this.openEditor,
      remove: this.removeLocal,
      manage: this.setPrivate,
    };
    return cardHeader(row, html`
      ${cameraHeader(row, this.cameraOpen && this.playback !== "pause", this.cameraAction)}
      ${menu(this, view)}
      ${this.layout === "cameras" ? cameraReturn(row.name, this.cameraAction) : this.disclosure(row)}
    `);
  }

  private disclosure({ id, name }: FleetPrinter) {
    const expanded = this.expanded;
    return html`<button type="button" class="card-details-toggle printers-card-disclosure"
      aria-label=${`${expanded ? "Hide" : "Show"} details, ${name}`} aria-controls=${this.readingsId}
      aria-expanded=${expanded} @click=${() => this.event("printers-card-disclosure", { printerId: id })}>
      <span><svg class=${`printers-card-disclosure-icon${expanded ? " expanded" : ""}`} viewBox="0 0 16 16" aria-hidden="true" focusable="false"><path d="m3 6 5 5 5-5"></path></svg></span>
    </button>`;
  }

  private facts(printer: Printer) {
    return guard([printer.details, printer.errors, this.expanded, this.noticesOpen], () =>
      cardFacts({
        details: printer.details ?? noDetails,
        door: doorRaised(printer),
        notices: printerMessages(printer, !this.expanded),
        warningsOnly: !this.expanded,
        open: this.noticesOpen,
        toggle: this.toggleNotices,
      }),
    );
  }

  private readings(row: FleetPrinter, local: Printer | undefined, admin: boolean, operable: boolean) {
    return html`${cardReadings(this, row, local, this.link, admin, operable)}
      ${local ? cardFilament(this, local, "snapshot" in row, admin) : nothing}`;
  }

  private job(row: FleetPrinter, local: Printer | undefined, operable: boolean) {
    if ("snapshot" in row && (!this.link || this.link.fresh || this.link.lastCloud != null))
      return cloudJob(row, this.link);
    return local
      ? publication(this, "printers-job", {
          properties: { printer: local, link: this.link, printTotal: this.printTotal, canOperate: operable },
        })
      : nothing;
  }

  private privateDialog(row: FleetPrinter) {
    const snapshot = this.link?.cloud.snapshot ?? ("snapshot" in row ? row.snapshot : undefined);
    return this.privateEditor && snapshot
      ? keyed(
          `${snapshot.account_id}:${snapshot.revision}:${this.privateEditor}`,
          publication(this, "printers-prusa", { properties: { snapshot, mode: this.privateEditor } }),
        )
      : nothing;
  }

  private cameraOptions() {
    return {
      layout: this.layout,
      mode: this.mode,
      playback: this.playback,
      interval: this.interval,
      maxFps: this.maxFps,
    };
  }
}

function viewOnly(access: Extract<Access, { role: "member" }>, printer: Printer) {
  const restricted = access.printer_ids !== null && !access.printer_ids.includes(printer.id);
  return html`<p class="quiet">${restricted ? "View only · Printer access restricted" : "View only · No verified print owner"}</p>`;
}

export { PrintersCard as element };
