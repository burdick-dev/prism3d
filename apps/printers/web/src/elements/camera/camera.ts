import "./camera.css";
import "./camera-tile.css";
import "./camera-floating.css";
import { runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { CameraScreen } from "../../camera/full-screen";
import { FloatingPlacement } from "../../camera/placement";
import { CameraMedia, type MediaInput, playbackKey, watchCameraSession } from "../../camera/playback";
import type { CameraAction, CameraActionDetail, CameraPresentation, FeedLight } from "../../camera/types";
import { watchCameraViewport } from "../../camera/viewport";
import { CameraZoom } from "../../camera/zoom";
import type { CameraPlayback } from "../../fleet-data/camera-fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import type { Camera } from "../../fleet-data/printers";
import { cameraStatusRow } from "./overlays";
import { cameraPresentation } from "./surface";

declare global {
  interface HTMLElementTagNameMap {
    "printers-camera": element;
  }
}

/** One playback surface. The fleet decides *which* views play and owns printer commands. */
export class element extends LitElement {
  static override properties = {
    printerId: { type: String, attribute: "printer-id" },
    presentation: { type: String, reflect: true },
    printer: { attribute: false },
    camera: { attribute: false },
    playback: { attribute: false },
    maxFps: { attribute: false },
    interval: { attribute: false },
    light: { attribute: false },
    hasSnapshot: { attribute: false },
  };

  declare printerId: string;
  declare presentation: CameraPresentation;
  declare printer: FleetPrinter | undefined;
  declare camera: Camera | undefined;
  declare playback: CameraPlayback;
  declare maxFps: number | null;
  declare interval: number;
  declare light: FeedLight;
  declare hasSnapshot: boolean;

  private readonly changed = () => this.requestUpdate();
  private readonly screen = new CameraScreen(this.changed);
  private readonly placement = new FloatingPlacement(this.changed);
  private readonly media = new CameraMedia(this.changed);
  private readonly zoom = new CameraZoom(this.changed);
  private canFloat = false;
  private leaving = false;
  private sourceKey = "";
  private viewKey = "";
  private unwatch: (() => void) | undefined;

  constructor() {
    super();
    this.printerId = "";
    this.presentation = "card";
    this.playback = "live";
    this.maxFps = 0;
    this.interval = 10;
    this.light = null;
    this.hasSnapshot = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  private get runtime() {
    return runtimeFor(this.ownerDocument);
  }

  private get record() {
    return !this.printerId || this.printer?.id === this.printerId ? this.printer : undefined;
  }

  private get cameraSource() {
    return this.camera ?? this.record?.camera;
  }

  private get sourceId() {
    return this.printerId || this.record?.id || "";
  }

  private get name() {
    return this.record?.name ?? this.sourceId;
  }

  private get fps() {
    const kind = this.cameraSource?.kind;
    return kind === "snapshot" || kind === "unsupported" ? 0 : this.maxFps;
  }

  private get input(): MediaInput | undefined {
    const { cameraSource, sourceId: id, fps, playback, interval, presentation } = this;
    if (this.leaving || !this.runtime.session || !cameraSource || !id || presentation === "row") return undefined;
    if (presentation === "floating" && !this.canFloat) return undefined;
    if (playback === "snapshot") return { id, camera: cameraSource, mode: "snapshot", fps: 0, interval };
    if (playback === "live" && fps !== null) return { id, camera: cameraSource, mode: "live", fps, interval };
    return undefined;
  }

  override connectedCallback() {
    super.connectedCallback();
    const view = this.ownerDocument.defaultView;
    const session = watchCameraSession(this.runtime, this.suspend);
    const viewport =
      view &&
      watchCameraViewport(view, (canFloat) => {
        this.canFloat = canFloat;
        this.changed();
      });
    view?.addEventListener("pagehide", this.pageHide);
    view?.addEventListener("pageshow", this.pageShow);
    this.unwatch = () => {
      session();
      viewport?.();
      view?.removeEventListener("pagehide", this.pageHide);
      view?.removeEventListener("pageshow", this.pageShow);
    };
    this.pageShow();
  }

  override disconnectedCallback() {
    this.unwatch?.();
    this.unwatch = undefined;
    this.placement.detach();
    this.zoom.reset();
    this.suspend();
    super.disconnectedCallback();
  }

  private pageHide = () => {
    this.leaving = true;
    this.suspend();
  };

  private pageShow = () => {
    this.leaving = false;
    this.changed();
  };

  private suspend = () => {
    this.media.stop();
    this.screen.detach();
    this.changed();
  };

  protected override willUpdate() {
    const surface = JSON.stringify([this.presentation, this.sourceId]);
    const input = this.input;
    const source = input ? playbackKey(input) : "";
    if (source !== this.sourceKey || surface !== this.viewKey) {
      this.media.stop();
      this.zoom.reset();
    }
    if (surface !== this.viewKey) {
      this.screen.detach();
      this.placement.detach();
      this.viewKey = surface;
    }
    this.sourceKey = source;
    if (this.presentation === "floating" && this.canFloat)
      this.placement.attach(this.ownerDocument.defaultView ?? undefined);
    else this.placement.detach();
  }

  protected override updated() {
    if (!this.isConnected || this.leaving) return;
    const host = this.querySelector<HTMLElement>(".printers-camera-media-slot, .printers-camera-snapshot") ?? undefined;
    this.media.attach(this.runtime, host, this.input);
    const target = this.presentation === "tile" ? ".printers-camera-tile" : ".printers-camera-feed";
    this.screen.attach(
      this.presentation === "preview" ? undefined : (this.querySelector<HTMLElement>(target) ?? undefined),
    );
  }

  private action = (action: CameraAction) => {
    const detail: CameraActionDetail = { printerId: this.sourceId, action };
    this.dispatchEvent(new CustomEvent("printers-camera-action", { detail, bubbles: true, composed: true }));
  };

  async focusAction(action: CameraAction) {
    await this.updateComplete;
    const button = this.querySelector<HTMLButtonElement>(`[data-camera-focus="${action}"]`);
    button?.focus({ preventScroll: true });
    return button !== null && this.ownerDocument.activeElement === button;
  }

  private toggleScreen = (event: MouseEvent) => {
    void this.screen.toggle(event.currentTarget, this.presentation !== "card" || !this.canFloat);
  };

  protected override render() {
    const printer = this.record;
    if (this.leaving) return nothing;
    if (!this.runtime.apiBase("printers")) return html`<p role="status">Printer cameras unavailable.</p>`;
    if (!this.runtime.session) return html`<p role="status">Sign in to see the camera.</p>`;
    const camera = this.cameraSource;
    if (printer && (this.presentation === "row" || (!camera && this.presentation === "tile"))) {
      return cameraStatusRow(printer, this.hasSnapshot, this.action);
    }
    if (!camera || !this.sourceId) return html`<p role="status">No camera.</p>`;
    if (this.presentation === "floating" && !this.canFloat) return nothing;
    return this.present(camera);
  }

  private present(camera: Camera) {
    const {
      zoom,
      screen,
      light,
      canFloat,
      action,
      toggleScreen: toggle,
      playback,
      fps,
      placement,
      media,
      name,
      presentation,
    } = this;
    return cameraPresentation({
      camera,
      printer: this.record,
      name,
      zoom,
      screen,
      light,
      canFloat,
      action,
      toggle,
      playback,
      fps,
      placement,
      media,
      presentation,
      canFill: !canFloat || screen.supportsNative(this.ownerDocument),
    });
  }
}
