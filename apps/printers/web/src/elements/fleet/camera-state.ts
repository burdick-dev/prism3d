import type { BrowserRuntime, ReadValue } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { CameraLights } from "../../camera/lights";
import { watchCameraViewport } from "../../camera/viewport";
import { canOperate } from "../../fleet-data/access";
import { cameraOffline, cameraPlayback, cameraResults } from "../../fleet-data/camera-fleet";
import { controlCameraLight } from "../../fleet-data/commands";
import type { FleetResults } from "../../fleet-data/fleet";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import type { Printer } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { publication } from "../../fleet-data/publication";
import type { CameraPreferences, FleetLayout } from "../../settings/preferences";
import { type FleetVisit, toggle } from "./visit";

const defaults = {
  liveFeeds: "all",
  maxFps: 0,
  maxLiveFeeds: 2,
  snapshotIntervalSeconds: 10,
  showWithoutCamera: true,
} as const;

type Preferences = ReadValue<CameraPreferences | null> | undefined;
type CameraAction = "toggle" | "play" | "float" | "dock" | "show-card" | "collapse" | "reopen" | "return";

export function cameraPlacement(
  fleet: readonly FleetPrinter[],
  results: FleetResults,
  links: ReadonlyMap<string, PrusaLink>,
  layout: FleetLayout,
  visit: FleetVisit,
  value: Preferences,
) {
  const enabled = layout === "cameras";
  const preferences = (value?.status === "ready" || value?.status === "failed" ? value.data : null) ?? defaults;
  const loading = !value || value.status === "loading";
  const shown = enabled ? cameraResults(results, preferences.showWithoutCamera, links) : results;
  const source = fleet.find((printer) => printer.id === visit.floating?.id);
  const floating =
    source?.camera && !cameraOffline(source) && source.camera.kind !== "unsupported" ? source : undefined;
  const playback = enabled
    ? cameraPlayback({
        results: shown,
        preferences,
        floating: floating?.id ?? null,
        loading,
        unavailable: value?.status === "failed",
        isHidden: visit.hidden,
        isPlayed: visit.hasPlayed,
      })
    : new Map();
  return {
    results: shown,
    hidden: results.shown.length - shown.shown.length,
    playback,
    maxFps: loading ? null : preferences.maxFps,
    interval: preferences.snapshotIntervalSeconds,
    floating,
  };
}

export class CameraState {
  private viewport: (() => void) | undefined;
  private canFloat = false;
  private lights: CameraLights | undefined;
  private pendingFloatingFocus: FleetVisit["floating"];
  private focusFrame: number | undefined;

  constructor(
    private readonly host: HTMLElement,
    private readonly visit: () => FleetVisit,
    private readonly current: (id: string) => Printer | undefined,
    private readonly update: () => void,
    private readonly notice: (text: string) => void,
  ) {}

  connect(runtime: BrowserRuntime) {
    this.lights = new CameraLights(async (printer, command, leaving) => {
      const current = () => {
        const access = runtime.session?.access;
        const row = this.current(printer.id);
        return access && row && canOperate(access, row) ? row : undefined;
      };
      const outcome = await controlCameraLight(runtime, printer, command, leaving, current);
      if (outcome && !outcome.ok && !leaving) this.notice(outcome.notice);
      return outcome?.ok === true;
    });
    const view = this.host.ownerDocument.defaultView;
    if (view)
      this.viewport = watchCameraViewport(view, (canFloat) => {
        this.canFloat = canFloat;
        if (!canFloat && this.visit().floating) this.dock();
      });
  }

  disconnect() {
    this.viewport?.();
    this.cancelFocus();
    this.release();
    this.lights = undefined;
  }

  release(leaving = false) {
    this.lights?.releaseAll(leaving);
  }

  dock() {
    const { floating } = this.visit();
    if (!floating) return;
    this.visit().floating = undefined;
    this.update();
    this.focus(floating.id, "float");
  }

  change(printer: FleetPrinter, action: CameraAction, layout: FleetLayout, waiting = false) {
    const id = printer.id;
    const visit = this.visit();
    switch (action) {
      case "toggle":
        if (layout === "cameras") this.toggleTile(id, waiting);
        else this.toggleCard(printer);
        break;
      case "play":
        visit.played.add(id);
        this.focus(id, visit.mode(id) === "card" ? "return" : "show-card");
        break;
      case "float":
        if (this.canFloat && (layout === "cameras" || visit.open.has(id))) {
          if (layout === "cameras") visit.played.add(id);
          this.cancelFocus();
          const target = { id, layout };
          visit.floating = target;
          this.pendingFloatingFocus = target;
        }
        break;
      case "dock":
        this.dock();
        return;
      case "show-card":
        visit.modes.set(id, "card");
        this.focus(id, "return");
        break;
      case "collapse":
        visit.modes.set(id, "row");
        if (visit.floating?.id === id) this.dock();
        this.focus(id, "reopen");
        break;
      case "reopen":
      case "return":
        visit.modes.set(id, "tile");
        this.focus(id, action === "return" ? "show-card" : "collapse");
        break;
    }
    this.update();
  }

  private toggleTile(id: string, waiting: boolean) {
    const visit = this.visit();
    if (waiting) {
      visit.played.add(id);
      return;
    }
    toggle(visit.muted, id);
    if (visit.floating?.id === id) this.dock();
  }

  private toggleCard(printer: FleetPrinter) {
    const visit = this.visit();
    const id = printer.id;
    if (toggle(visit.open, id)) {
      const local = this.current(id);
      if (local && !printer.camera?.buddy) this.lights?.turnOn(local);
    } else {
      this.lights?.release(this.current(id)?.id ?? id);
      if (visit.floating?.id === id) this.dock();
    }
  }

  private focus(id: string, action: string) {
    this.cancelFocus();
    this.focusFrame = this.host.ownerDocument.defaultView?.requestAnimationFrame(() => {
      this.focusFrame = undefined;
      const card = Array.from(this.host.querySelectorAll<HTMLElement>("printers-card")).find(
        (node) => node.getAttribute("printer-id") === id,
      );
      this.focusIn(card, action);
    });
  }

  private cancelFocus() {
    this.pendingFloatingFocus = undefined;
    if (this.focusFrame !== undefined) this.host.ownerDocument.defaultView?.cancelAnimationFrame(this.focusFrame);
    this.focusFrame = undefined;
  }

  focusFloating = (node: HTMLElement) => {
    const target = this.pendingFloatingFocus;
    if (!target || node.getAttribute("printer-id") !== target.id || !(node instanceof LitElement)) return;
    // Publications configure the element before insertion; its controls exist after the first update.
    void node.updateComplete.then(
      () => {
        if (this.pendingFloatingFocus !== target) return;
        this.pendingFloatingFocus = undefined;
        if (node.isConnected && this.visit().floating === target) this.focusIn(node, "dock");
      },
      () => {
        if (this.pendingFloatingFocus === target) this.pendingFloatingFocus = undefined;
      },
    );
  };

  private focusIn(root: HTMLElement | undefined, action: string) {
    const focus = root?.querySelector<HTMLElement>(`[data-camera-focus="${action}"]`);
    (focus ?? this.host.querySelector<HTMLElement>('[data-fleet-layout="cameras"]'))?.focus({ preventScroll: true });
  }
}

export function floatingCamera(
  host: HTMLElement,
  printer: FleetPrinter | undefined,
  maxFps: number | null,
  attached: (node: HTMLElement) => void,
) {
  return printer
    ? html`<div class="printers-fleet-floating">
    ${publication(host, "printers-camera", {
      attributes: { "printer-id": printer.id, presentation: "floating" },
      properties: { printer, playback: "live", maxFps },
      attached,
    })}
  </div>`
    : nothing;
}
