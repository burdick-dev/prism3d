import { ResourceController } from "@prism3d/shared/runtime";
import { html, nothing, type PropertyValues } from "lit";
import type { Printer } from "../../fleet-data/printers";
import { FleetReadError, printersResource } from "../../fleet-data/resources";
import { OverlayError, type OverlayPrinter } from "../../settings/overlay-api";
import { defaultOverlay, type OverlayOptions } from "../../settings/overlay-options";
import { answer, banner, SettingsElement } from "../../settings/view";
import { controls } from "./controls";
import { LinkPanel } from "./link-panel";
import { builderPreview, PreviewPlayback } from "./preview-playback";
import "./streaming-overlays.css";
import "./preview-artwork.css";

const tabs = ["builder", "tokens"] as const;
type Tab = (typeof tabs)[number];

function hasSharedCamera({ camera }: OverlayPrinter) {
  return !!camera && !camera.buddy && camera.kind !== "unsupported";
}

class PrintersStreamingOverlays extends SettingsElement {
  private readonly fleet = new ResourceController<Printer[]>(this);
  private readonly links = new LinkPanel(this, {
    uid: this.uid,
    runtime: () => this.runtime,
    checkAuth: (error) => this.checkAuth(error),
    refreshFleet: () => this.fleet.retry(),
  });
  private readonly playback = new PreviewPlayback(this, () => {
    const printer = this.printer;
    return printer ? { printer, base: this.runtime.apiBase("printers"), fps: this.options.fps } : undefined;
  });
  private tab: Tab = "builder";
  private options = defaultOverlay;
  private source = "";
  private subscribed = false;
  private sourceIdentity = "";
  private authReported = false;

  private get active() {
    return this.admin && !!this.settings?.visible && this.settings.installed.some(({ id }) => id === "printers");
  }

  private get printer() {
    const fleet = answer(this.fleet.value);
    return fleet?.find(({ id }) => id === this.source) ?? fleet?.[0];
  }

  override disconnectedCallback() {
    this.reset();
    super.disconnectedCallback();
  }

  protected override willUpdate(changed: PropertyValues<this>) {
    const active = this.active;
    if ((changed.has("settings") && this.sessionChanged(changed.get("settings"))) || (!active && this.subscribed)) {
      this.reset();
    }
    if (active && changed.has("settings")) this.followBookmark(changed.get("settings")?.returnUrl.hash);
    this.watchFleet(active);
    this.links.watch(active && this.tab === "tokens");
    this.updatePreviewSource();
  }

  private followBookmark(previous: string | undefined) {
    const hash = this.settings?.returnUrl.hash;
    if (this.subscribed && hash === previous) return;
    this.pickTab(hash === "#overlay-tokens" || hash === "#overlay-browser-source" ? "tokens" : "builder");
  }

  private watchFleet(active: boolean) {
    if (active === this.subscribed) return;
    this.subscribed = active;
    this.fleet.use(active ? this.runtime : undefined, active ? printersResource : undefined);
  }

  private updatePreviewSource() {
    const printer = this.printer;
    const identity = printer ? JSON.stringify([printer.id, printer.overlay_revision]) : "";
    if (this.sourceIdentity !== identity) {
      this.sourceIdentity = identity;
      this.playback.disable();
    }
  }

  protected override updated() {
    const read = this.fleet.value;
    if (read?.status === "failed") this.checkAuth(read.error);
  }

  private checkAuth(error: unknown) {
    if (
      !(error instanceof OverlayError || error instanceof FleetReadError) ||
      error.status !== 401 ||
      this.authReported
    )
      return;
    this.authReported = true;
    this.signIn();
  }

  private reset() {
    this.tab = "builder";
    this.options = defaultOverlay;
    this.authReported = false;
    this.source = "";
    this.playback.disable();
    this.links.reset();
  }

  private pickTab(tab: Tab, focus = false) {
    if (this.tab !== tab) {
      this.tab = tab;
      this.playback.disable();
      this.links.clearIssued();
      this.requestUpdate();
    }
    if (focus) this.querySelector<HTMLElement>(`[data-overlay-tab="${tab}"]`)?.focus();
  }

  private moveTab(event: KeyboardEvent, tab: Tab) {
    let next: Tab;
    switch (event.key) {
      case "Home":
        next = "builder";
        break;
      case "End":
        next = "tokens";
        break;
      case "ArrowLeft":
      case "ArrowRight":
        next = tab === "builder" ? "tokens" : "builder";
        break;
      default:
        return;
    }
    event.preventDefault();
    this.pickTab(next, true);
  }

  private tabList() {
    return html`<div class="overlay-tabs printers-streaming-overlays-tabs">
      <div class="printers-streaming-overlays-tab-list" role="tablist" aria-label="Streaming overlays">
        ${tabs.map(
          (tab) => html`
          <button type="button" class="printers-streaming-overlays-button" role="tab" data-overlay-tab=${tab} id=${`${this.uid}-${tab}`}
            aria-controls=${this.uid} aria-selected=${this.tab === tab ? "true" : "false"} tabindex=${this.tab === tab ? 0 : -1}
            @click=${() => this.pickTab(tab)} @keydown=${(event: KeyboardEvent) => this.moveTab(event, tab)}>
            ${tab === "builder" ? "Overlay builder" : "Overlay tokens"}</button>
        `,
        )}
      </div>
      ${
        this.tab === "tokens"
          ? html`<button type="button" class="printers-streaming-overlays-button" @click=${() => {
              this.options = defaultOverlay;
              this.source = "";
              this.pickTab("builder", true);
            }}>New overlay</button>`
          : nothing
      }
    </div>`;
  }

  private patch(patch: Partial<OverlayOptions>) {
    this.links.clearIssued();
    if (patch.video !== undefined && patch.video !== this.options.video) this.playback.disable();
    this.options = { ...this.options, ...patch };
    this.requestUpdate();
  }

  private builder(printer: OverlayPrinter, fleet: OverlayPrinter[]) {
    const hasCamera = hasSharedCamera(printer);
    const options = { ...this.options, video: this.options.video && hasCamera };
    return html`<div class="overlay-builder printers-streaming-overlays-builder">
      ${builderPreview(printer, options, this.playback, this.links)}
      ${controls({
        printer,
        printers: fleet,
        hasCamera,
        options,
        change: (patch) => this.patch(patch),
        select: (id) => {
          this.source = id;
          this.playback.disable();
          this.links.clearIssued();
          this.requestUpdate();
        },
      })}
      ${this.links.builderLinks()}
    </div>`;
  }

  private breadcrumb() {
    const href = this.href("/settings?category=printers");
    return html`<p class="overlay-path printers-streaming-overlays-path">Settings / <a class="printers-streaming-overlays-back"
      href=${href} @click=${(event: MouseEvent) => {
        if (event.button || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        event.preventDefault();
        this.settings?.navigate(href);
      }}>Printers</a></p>`;
  }

  private fleetError() {
    return html`<div class="overlay-failure printers-streaming-overlays-failure">
      ${banner("Could not read the printers. Any printers shown may be out of date.")}
      <button type="button" class="secondary printers-streaming-overlays-button" @click=${() => this.fleet.retry()}>Try again</button>
    </div>`;
  }

  private panel(failed: boolean) {
    const fleet = answer(this.fleet.value);
    const printer = this.printer;
    if (this.tab === "tokens") return this.links.tokenPanel(fleet ?? []);
    if (printer && fleet) return this.builder(printer, fleet);
    if (failed) return nothing;
    return html`<p role="status">${fleet ? "Add a printer to create an overlay." : "Loading printers…"}</p>`;
  }

  protected override render() {
    if (!this.active) return nothing;
    const failed = this.fleet.value?.status === "failed";
    return html`<div class="streaming-overlays printers-streaming-overlays-page">
      ${this.breadcrumb()}
      <header class="settings-heading-row settings-page-heading-row">
        <h1 class="printers-streaming-overlays-title">Streaming overlays</h1><span class="settings-scope settings-page-scope">Workshop</span>
      </header>
      ${this.tabList()}
      ${failed ? this.fleetError() : nothing}
      <div id=${this.uid} role="tabpanel" aria-labelledby=${`${this.uid}-${this.tab}`}>
        ${this.panel(failed)}
      </div>
    </div>`;
  }
}

export { PrintersStreamingOverlays as element };
