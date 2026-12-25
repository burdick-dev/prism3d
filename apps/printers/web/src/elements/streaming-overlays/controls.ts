import { html, nothing, type TemplateResult } from "lit";
import { learnMore } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import type { OverlayPrinter } from "../../settings/overlay-api";
import {
  defaultOverlay,
  fieldLabels,
  fields,
  frameRate,
  type OverlayOptions,
  styles,
} from "../../settings/overlay-options";
import { cameraFrameRates } from "../../settings/preferences";

export function overlaySelect(
  label: string,
  value: string | number,
  choices: readonly (readonly [string | number, string])[],
  change: (value: string) => void,
  disabled = false,
) {
  return html`<label class="printers-streaming-overlays-field">${label}
    <select class="printers-streaming-overlays-input" ?disabled=${disabled}
      @change=${(event: Event) => {
        if (event.currentTarget instanceof HTMLSelectElement) change(event.currentTarget.value);
      }}>
      ${choices.map(([item, name]) => html`<option value=${item} .selected=${item === value}>${name}</option>`)}
    </select>
  </label>`;
}

function toggle(label: string, checked: boolean, change: (on: boolean) => void, disabled = false) {
  return html`<label class="overlay-check printers-streaming-overlays-check">
    <input class="printers-streaming-overlays-checkbox" type="checkbox" ?disabled=${disabled} .checked=${checked}
      @change=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) change(event.currentTarget.checked);
      }}>
    ${label}
  </label>`;
}

function grouped(children: TemplateResult | TemplateResult[]) {
  return html`<div class="overlay-choices printers-streaming-overlays-choices">${children}</div>`;
}

type Props = {
  options: OverlayOptions;
  change(patch: Partial<OverlayOptions>): void;
  printer: OverlayPrinter;
  printers: OverlayPrinter[];
  select(id: string): void;
  hasCamera: boolean;
};

const textSizes = [
  ["small", "Small"],
  ["medium", "Medium"],
  ["large", "Large"],
] as const;

function outputControls(options: OverlayOptions, change: Props["change"]) {
  return html`
    ${grouped(
      (["landscape", "portrait"] as const).map(
        (layout) => html`
      <button type="button" class="printers-streaming-overlays-button" aria-pressed=${layout === options.layout ? "true" : "false"}
        @click=${() => change({ layout })}>${layout === "landscape" ? "Landscape" : "Portrait"}</button>
    `,
      ),
    )}
    ${grouped(html`
      ${overlaySelect(
        "Frame rate",
        options.fps,
        cameraFrameRates.map((fps) => [fps, frameRate(fps)]),
        (value) => change({ fps: Number(value) }),
      )}
      ${overlaySelect("Text size", options.size, textSizes, (value) => {
        const size = textSizes.find(([item]) => item === value)?.[0];
        if (size) change({ size });
      })}
    `)}
  `;
}

function source({ options, change, printer, printers, select, hasCamera }: Props) {
  const keyFramesOnly =
    options.video && options.fps > 0 && (printer.camera?.kind === "rtsp" || printer.camera?.kind === "webrtc");
  return html`<section class="settings-card settings-page-card overlay-controls printers-streaming-overlays-stack"
    id="overlay-source" tabindex="-1" aria-label="Source">
    <h2 class="settings-page-card-title">Source</h2>
    ${learnMore(settingsHelp["overlay-source"])}
    <select class="printers-streaming-overlays-input" aria-label="Printer"
      @change=${(e: Event) => {
        if (e.currentTarget instanceof HTMLSelectElement) select(e.currentTarget.value);
      }}>
      ${printers.map(
        ({ id, name, model }) => html`
        <option value=${id} .selected=${id === printer.id}>${name} · ${model.name}</option>
      `,
      )}
    </select>
    ${outputControls(options, change)}
    ${toggle("Include camera video", options.video, (video) => change({ video }), !hasCamera)}
    ${!hasCamera ? html`<p class="hint">This printer has no supported shared camera.</p>` : nothing}
    ${keyFramesOnly ? html`<p class="hint">A limit shows only key frames. For smoother video, choose Original.</p>` : nothing}
  </section>`;
}

function details({ options, change }: Props) {
  return html`<section class="settings-card settings-page-card overlay-controls printers-streaming-overlays-stack"
    id="overlay-details" tabindex="-1" aria-label="Shared details">
    <header class="settings-heading-row settings-page-heading-row">
      <h2 class="settings-page-card-title">Shared details</h2>
      <button type="button" class="link" @click=${() => change({ fields: defaultOverlay.fields })}>Reset</button>
    </header>
    ${learnMore(settingsHelp["overlay-details"])}
    <div class="overlay-fields printers-streaming-overlays-fields">
      ${fields.map((field) =>
        toggle(fieldLabels[field], options.fields.includes(field), (checked) =>
          change({
            fields: checked ? [...options.fields, field] : options.fields.filter((item) => item !== field),
          }),
        ),
      )}
    </div>
    <p class="hint">File names are off by default.</p>
  </section>`;
}

function appearance({ options, change }: Props) {
  const gradient = (part: "from" | "to", label: string) => html`
    <input type="color" class="printers-streaming-overlays-color" aria-label=${label} .value=${options[part]}
      @input=${(event: Event) => {
        if (event.currentTarget instanceof HTMLInputElement) change({ [part]: event.currentTarget.value });
      }}>
  `;
  return html`<section class="settings-card settings-page-card overlay-controls printers-streaming-overlays-stack"
    id="overlay-appearance" tabindex="-1" aria-label="Appearance">
    <h2 class="settings-page-card-title">Appearance</h2>
    ${learnMore(settingsHelp["overlay-appearance"])}
    ${grouped(
      (["classic", "ribbon", "minimal"] as const).map(
        (style) => html`
      <button type="button" class="printers-streaming-overlays-button" aria-pressed=${style === options.style ? "true" : "false"}
        @click=${() => change({ style })}>${styles[style]}</button>
    `,
      ),
    )}
    <div class="overlay-backdrop printers-streaming-overlays-backdrop">
      <label class="printers-streaming-overlays-range-label">Backdrop opacity <span aria-hidden="true">${options.opacity}%</span>
        <input type="range" class="printers-streaming-overlays-range" min="0" max="100" .value=${String(options.opacity)}
          aria-valuetext=${`${options.opacity}%`} @input=${(event: Event) => {
            if (event.currentTarget instanceof HTMLInputElement) change({ opacity: Number(event.currentTarget.value) });
          }}>
      </label>
      ${gradient("from", "Gradient start")}${gradient("to", "Gradient end")}
    </div>
    ${toggle("Show Prism3D logo", options.logo, (logo) => change({ logo }))}
  </section>`;
}

export function controls(props: Props) {
  return html`<div class="overlay-settings printers-streaming-overlays-stack printers-streaming-overlays-controls">
    ${source(props)}${details(props)}${appearance(props)}
  </div>`;
}
