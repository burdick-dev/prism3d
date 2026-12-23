import { type Access, type ReadValue, ResourceController, runtimeFor, type Session } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { fleetResults, type FleetView } from "../../fleet-data/fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { printerHref } from "../../fleet-data/links";
import type { Printer, PrinterModel } from "../../fleet-data/printers";
import type { PrusaPrinter } from "../../fleet-data/prusa-fleet";
import { combineFleet } from "../../fleet-data/prusa-links";
import { modelsResource, printersResource } from "../../fleet-data/resources";
import { type CameraPreferences, cameraPreferences, type FleetLayout, type FleetPreference, fleetPreference } from "../../settings/preferences";
import { cameraPlacement, CameraState, floatingCamera } from "./camera-state";
import { CloudDemand, cloudForVisit } from "./cloud";
import { Masonry } from "./masonry";
import { fleetNotices } from "./notices";
import { fleetCards } from "./placement";
import { statusFilters, toolbar } from "./toolbar";
import { FleetVisit } from "./visit";
import "./fleet.css";

const guest: Access = { role: "guest" };
const emptyPersonal: PrusaPrinter[] = [];
let instances = 0;

function answer<T>(read: ReadValue<T> | undefined) {
  return read?.status === "ready" || read?.status === "failed" ? read.data : undefined;
}

class PrintersFleet extends LitElement {
  private readonly searchId = `printers-search-${++instances}`;
  private readonly fleet = new ResourceController<Printer[]>(this);
  private readonly models = new ResourceController<PrinterModel[]>(this);
  private readonly viewPreference = new ResourceController<FleetPreference | null>(this);
  private readonly cameraPreference = new ResourceController<CameraPreferences | null>(this);
  private readonly personal = new ResourceController<PrusaPrinter[] | null>(this);
  private readonly masonry = new Masonry();
  private readonly cameras = new CameraState(
    this, () => this.visit, (id) => this.current(id), () => this.requestUpdate(), (message) => {
      this.notice = message;
      this.requestUpdate();
    },
  );
  private demand: CloudDemand | undefined;
  private session: Session | null = null;
  private listeners: AbortController | undefined;
  private expiryTimer: ReturnType<typeof setTimeout> | undefined;
  private privatePoll: ReturnType<typeof setInterval> | undefined;
  private privateVisit = 0;
  private visit = new FleetVisit();
  private combined = combineFleet(null, [], null);
  private notice: string | undefined;
  private pollFailed = false;
  private cameraEnabled = false;

  private get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  private get access() {
    return this.runtime.session?.access ?? guest;
  }

  private get layout() {
    return this.visit.layout ?? answer(this.viewPreference.value)?.layout ?? "cards";
  }

  protected override createRenderRoot() {
    return this;
  }

  override connectedCallback() {
    super.connectedCallback();
    this.fleet.use(this.runtime, printersResource);
    this.models.use(this.runtime, modelsResource);
    this.viewPreference.use(this.runtime, fleetPreference);
    this.cameras.connect(this.runtime);
    this.demand = new CloudDemand((failed, denied) => {
      this.pollFailed = failed;
      if (denied) this.refreshPrivate();
      else this.personal.retry();
      this.requestUpdate();
    }, this.ownerDocument);
    this.refreshPrivate();
    this.bindEvents();
  }

  override disconnectedCallback() {
    this.cameras.disconnect();
    this.masonry.disconnect();
    this.demand?.stop();
    this.listeners?.abort();
    this.cameraEnabled = false;
    clearTimeout(this.expiryTimer);
    clearInterval(this.privatePoll);
    super.disconnectedCallback();
  }

  private bindEvents() {
    const listeners = new AbortController();
    this.listeners = listeners;
    const options = { signal: listeners.signal };
    const window = this.ownerDocument.defaultView;
    this.addEventListener("printers-fleet-return", this.returned, options);
    this.addEventListener("printers-prusa-recheck", this.refreshPrivate, options);
    this.addEventListener("printers-card-disclosure", this.disclose, options);
    this.addEventListener("printers-camera-action", this.cameraAction, options);
    this.addEventListener("focusin", this.keepLayout, options);
    this.addEventListener("pointerdown", this.keepLayout, options);
    window?.addEventListener("focus", this.refreshPrivate, options);
    window?.addEventListener("pagehide", this.leave, options);
    window?.addEventListener("pageshow", this.restored, options);
    this.ownerDocument.addEventListener("visibilitychange", this.refreshPrivate, options);
    this.privatePoll = setInterval(() => {
      if (!this.ownerDocument.hidden && this.personal.value?.status === "ready" && this.personal.value.data !== null) this.personal.retry();
    }, 10_000);
  }

  private returned = (event: Event) => {
    if (event instanceof CustomEvent) this.notice = event.detail?.notice;
    this.refreshPrivate();
    this.requestUpdate();
  };

  private refreshPrivate = () => {
    this.demand?.stop();
    this.pollFailed = false;
    const visible = !this.ownerDocument.hidden && this.access.role !== "guest";
    this.personal.use(this.runtime, visible ? cloudForVisit(++this.privateVisit) : undefined);
    this.requestUpdate();
  };

  private leave = () => {
    this.cameras.release(true);
    this.demand?.stop();
    this.personal.use(undefined, undefined);
  };

  private restored = (event: PageTransitionEvent) => {
    if (!event.persisted) return;
    this.visit = new FleetVisit();
    this.viewPreference.retry();
    this.refreshPrivate();
  };

  private keepLayout = () => {
    if (!this.visit.layout && this.viewPreference.value?.status === "loading") this.visit.layout = this.layout;
  };

  private change = (patch: Partial<FleetView>) => {
    this.visit.filters = { ...this.visit.filters, ...patch };
    this.requestUpdate();
  };

  private selectLayout = (layout: FleetLayout) => {
    if (layout !== "cameras" && this.visit.floating?.layout === "cameras") this.cameras.dock();
    this.visit.layout = layout;
    this.requestUpdate();
  };

  private add = () => {
    this.dispatchEvent(new CustomEvent("printer-editor-open", { detail: { mode: "add" }, bubbles: true, composed: true }));
  };

  private disclose = (event: Event) => {
    const id = event instanceof CustomEvent ? event.detail?.printerId : undefined;
    const layout = this.layout;
    if (typeof id !== "string" || layout === "cameras") return;
    this.keepLayout();
    this.visit.toggleDetails(id, layout);
    this.requestUpdate();
  };

  private cameraAction = (event: Event) => {
    if (!(event instanceof CustomEvent)) return;
    const printer = this.combined.fleet.find(({ id }) => id === event.detail?.printerId);
    if (printer) this.cameras.change(printer, event.detail.action, this.layout);
  };

  private current(id: string) {
    if (this.fleet.value?.status !== "ready") return undefined;
    const local = this.combined.links.get(id)?.local.id ?? id;
    return this.fleet.value.data.find((printer) => printer.id === local);
  }

  protected override willUpdate() {
    if (this.session !== this.runtime.session) {
      if (this.session) {
        this.visit = new FleetVisit();
        this.notice = undefined;
      }
      this.session = this.runtime.session;
      this.refreshPrivate();
    }
    const personal = this.personal.value?.status === "ready" ? this.personal.value.data ?? emptyPersonal : emptyPersonal;
    const rows = answer(this.fleet.value) ?? null;
    this.combined = combineFleet(rows, personal, answer(this.models.value) ?? null);
    this.bindCameras(this.combined.fleet);
    this.scheduleExpiry(this.combined.expires);
    this.demand?.use(this.runtime, this.combined.fleet, personal);
  }

  private bindCameras(rows: readonly FleetPrinter[]) {
    const enabled = this.layout === "cameras" || rows.some(({ camera }) => !!camera);
    if (enabled !== this.cameraEnabled) {
      this.cameraEnabled = enabled;
      this.cameraPreference.use(this.runtime, enabled ? cameraPreferences : undefined);
    }
    const floating = this.visit.floating;
    if (floating && !rows.find(({ id }) => id === floating.id)?.camera) this.visit.floating = undefined;
  }

  private scheduleExpiry(at: number) {
    clearTimeout(this.expiryTimer);
    if (Number.isFinite(at)) this.expiryTimer = setTimeout(() => this.requestUpdate(), Math.max(0, at - Date.now()));
  }

  protected override updated() {
    this.masonry.use(this);
  }

  protected override render() {
    const { fleet, links } = this.combined;
    if (!this.session) return html`<p role="status">Checking workshop access…</p>`;
    const filters = this.visit.filters;
    const layout = this.layout;
    const raw = fleetResults(fleet, filters);
    const camera = cameraPlacement(fleet, raw, links, layout, this.visit, this.cameraPreference.value);
    const { results, hidden, playback, maxFps, interval, floating } = camera;
    const access = this.access;
    const cloudAvailable = this.personal.value?.status === "ready" && this.personal.value.data !== null;
    const loading = !fleet.length && (!answer(this.fleet.value) || this.personal.value?.status === "loading");
    return html`${this.header(access.role === "admin")}
      ${fleetNotices({
        fleet: this.fleet.value,
        note: this.notice,
        privateFailed: this.personal.value?.status === "failed",
        pollFailed: this.pollFailed,
        camera: this.cameraPreference.value,
        maxFps,
        retryPrivate: this.refreshPrivate,
        retryCamera: () => this.cameraPreference.retry(),
      })}
      ${statusFilters(fleet, filters.status, results.searching, this.change)}
      ${toolbar({ id: this.searchId, hasPrinters: fleet.length > 0, view: filters, results, layout, hidden, change: this.change, selectLayout: this.selectLayout })}
      ${fleetCards(
        { host: this, visit: this.visit, results, layout, links, access, cloudAvailable, playback, interval, maxFps },
        { hasPrinters: fleet.length > 0, loading, hidden, change: this.change, add: this.add },
      )}
      ${floatingCamera(this, floating, maxFps)}`;
  }

  private header(admin: boolean) {
    return html`<header class="heading printers-fleet-heading">
      <div><h1>Printers</h1><p class="printers-fleet-description">A live view of the machines in your workshop.</p></div>
      ${admin ? html`<div class="printer-actions printers-fleet-actions">
        <a class="printers-fleet-timelapses" href=${printerHref(this.ownerDocument, "/timelapses")}>Timelapses</a>
        <button type="button" class="printers-fleet-add" aria-label="Add printer" @click=${this.add}>
          <span class="printers-fleet-long">Add printer</span><span class="printers-fleet-short">+ Add</span>
        </button>
      </div>` : nothing}
    </header>`;
  }

}

export { PrintersFleet as element };
