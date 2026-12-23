import { html, nothing } from "lit";
import type { OverlayPrinter } from "../../settings/overlay-api";
import { type OverlayOptions, outputSize } from "../../settings/overlay-options";
import { graphics } from "./graphics";
import type { LinkPanel } from "./link-panel";
import type { PreviewPlayback } from "./preview-playback";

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
    ${graphics(printer, options, media)}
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
  return html`<section class="settings-card settings-page-card overlay-preview printers-streaming-overlays-stack">
    <header class="settings-heading-row settings-page-heading-row">
      <h2 class="settings-page-card-title">Preview</h2>
      ${
        options.video
          ? html`<button type="button" class="link" @click=${() => playback.toggle()}>${playback.enabled ? "Hide preview" : "Show preview"}</button>`
          : nothing
      }
    </header>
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
