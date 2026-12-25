import { html, nothing, type ReactiveController } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import { graphics } from "../../overlay/graphics";
import { previewData } from "../../overlay/preview-data";
import type { OverlayPrinter } from "../../settings/overlay-api";
import { type OverlayOptions, outputSize } from "../../settings/overlay-options";
import type { SettingsElement } from "../../settings/view";
import { playCamera } from "./camera-preview";
import type { LinkPanel } from "./link-panel";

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

function cameraStatus(playback: PreviewPlayback) {
  switch (playback.status) {
    case "live":
      return nothing;
    case "waiting":
      return html`<p role="status">Waiting for a new frame…</p>`;
    case "unreachable":
    case "unplayable":
      return html`
        <p role="alert">${playback.status === "unplayable" ? "This browser can't play the camera's video." : "The camera could not be reached."}</p>
        <button type="button" class="secondary" @click=${() => playback.retry()}>Try again</button>
      `;
    case "connecting":
    case undefined:
      return html`<p role="status">Connecting to the camera…</p>`;
  }
}

function previewFrame(printer: OverlayPrinter, options: OverlayOptions, playback: PreviewPlayback) {
  const playing = options.video && playback.enabled;
  const media = playing
    ? html`<div class="overlay-media printers-streaming-overlays-media" data-preview-camera></div>`
    : nothing;
  const status = playing ? cameraStatus(playback) : nothing;
  return html`<div class="overlay-frame printers-streaming-overlays-frame" data-layout=${options.layout}>
    ${graphics("printers-streaming-overlays", previewData(printer), options, media)}
    ${status === nothing ? nothing : html`<div class="printers-streaming-overlays-camera-status">${status}</div>`}
  </div>`;
}

export function builderPreview(
  printer: OverlayPrinter,
  options: OverlayOptions,
  playback: PreviewPlayback,
  links: LinkPanel,
) {
  const empty = !options.video && !options.fields.length;
  const frame = previewFrame(printer, options, playback);
  return html`<section class="settings-card settings-page-card overlay-preview printers-streaming-overlays-stack"
    id="overlay-preview" tabindex="-1" aria-label="Preview">
    <header class="settings-heading-row settings-page-heading-row">
      <h2 class="settings-page-card-title">Preview</h2>
      ${
        options.video
          ? html`<button type="button" class="link" @click=${() => playback.toggle()}>${playback.enabled ? "Hide preview" : "Show preview"}</button>`
          : nothing
      }
    </header>
    ${learnMore(settingsHelp["overlay-preview"])}
    ${links.output(frame)}
    <p class="quiet">${outputSize(options)}</p>
    <div class="overlay-choices printers-streaming-overlays-choices">
      <button type="button" class="secondary printers-streaming-overlays-button" @click=${(event: Event) =>
        links.openOutput(event.currentTarget)}>View output</button>
      <button type="button" class="printers-streaming-overlays-button" ?disabled=${empty} @click=${(event: Event) =>
        links.openCreation(event.currentTarget, printer, options)}>Create OBS link</button>
    </div>
    ${empty ? html`<p class="hint">Include camera video or select at least one shared detail.</p>` : nothing}
  </section>`;
}
