import type { ReactiveController } from "lit";
import type { OverlayPrinter } from "../../settings/overlay-api";
import type { SettingsElement } from "../../settings/view";
import { playCamera } from "./camera-preview";

type CameraStatus = Parameters<Parameters<typeof playCamera>[4]>[0];

/** Connects the opted-in preview to its current DOM surface, including when moved into the output dialog. */
export class PreviewPlayback implements ReactiveController {
  enabled = false;
  status: CameraStatus | undefined;
  private playback: { host: HTMLElement; key: string; stop(): void } | undefined;

  constructor(
    private readonly element: SettingsElement,
    private readonly source: () => { printer: OverlayPrinter; base: string | undefined; fps: number } | undefined,
  ) {
    element.addController(this);
  }

  hostUpdated() {
    const host = this.element.querySelector<HTMLElement>("[data-preview-camera]");
    const source = this.enabled && host ? this.source() : undefined;
    if (!host || !source) {
      this.stop();
      return;
    }
    const { printer, base, fps } = source;
    if (!base) return;
    const key = JSON.stringify([
      printer.id,
      printer.camera?.kind,
      printer.camera?.revision ?? printer.camera?.orientation?.revision,
      printer.camera?.shown,
      printer.camera_rotation,
      fps,
    ]);
    if (host === this.playback?.host && key === this.playback.key) return;
    this.stop();
    const stop = playCamera(host, printer, base, fps, (status) => {
      this.status = status;
      this.element.requestUpdate();
    });
    this.playback = { host, key, stop };
  }

  hostDisconnected() {
    this.disable();
  }

  toggle() {
    this.enabled = !this.enabled;
    this.element.requestUpdate();
  }

  disable() {
    this.enabled = false;
    this.stop();
  }

  retry() {
    this.stop();
    this.element.requestUpdate();
  }

  private stop() {
    this.playback?.stop();
    this.playback = undefined;
    this.status = undefined;
  }
}
