import { html, nothing, type TemplateResult } from "lit";
import { fieldLabels, type OverlayOptions } from "../settings/overlay-options";

export type OverlayData = {
  name?: string | undefined;
  model?: string | undefined;
  status?: string | undefined;
  file?: string | undefined;
  progress?: number | undefined;
  layer?: number | undefined;
  total_layers?: number | undefined;
  left?: number | undefined;
  nozzle?: number | undefined;
  bed?: number | undefined;
  chamber?: number | undefined;
};

function visibleData(data: OverlayData, fields: OverlayOptions["fields"]): OverlayData {
  const visible: OverlayData = {};
  for (const field of fields) {
    if (field === "layers") {
      visible.layer = data.layer;
      visible.total_layers = data.total_layers;
    } else if (field === "name" || field === "model" || field === "status" || field === "file") {
      visible[field] = data[field]?.trim();
    } else {
      visible[field] = data[field];
    }
  }
  return visible;
}

function timeLeft(seconds: number) {
  if (!seconds) return "0 min left";
  const minutes = Math.max(1, Math.round(seconds / 60));
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return hours ? (rest ? `${hours} h ${rest} min left` : `${hours} h left`) : `${minutes} min left`;
}

type Artwork = {
  readonly data: OverlayData;
  readonly options: OverlayOptions;
  readonly css: (...parts: string[]) => string;
  readonly pill: string;
};

function temperatures({ data, css, pill }: Artwork) {
  return (["nozzle", "bed", "chamber"] as const).flatMap((id) => {
    const value = data[id];
    return value === undefined
      ? []
      : [html`<span class=${`${css("temperature")} ${pill}`}>${fieldLabels[id]} ${Math.round(value)}°C</span>`];
  });
}

function headline({ data: { progress, left }, css, pill, options }: Artwork) {
  if (progress === undefined && left === undefined) return nothing;
  return html`<div class=${`${css("headline")} ${pill}`}>
    ${progress === undefined ? nothing : html`<span class=${css("percent")} data-style=${options.style}>${Math.round(progress)}%</span>`}
    ${left === undefined ? nothing : html`<span>${timeLeft(left)}</span>`}
  </div>`;
}

function job(artwork: Artwork) {
  const {
    data: { progress, left, layer, total_layers, file },
    css,
    options,
    pill,
  } = artwork;
  if (progress === undefined && left === undefined && layer === undefined && !file) return nothing;
  return html`<div class=${css("job")} data-style=${options.style}>
    ${headline(artwork)}
    ${layer === undefined ? nothing : html`<span class=${pill}>${total_layers === undefined ? `Layer ${layer}` : `Layer ${layer} of ${total_layers}`}</span>`}
    ${file ? html`<span class=${`${css("ellipsis")} ${pill}`} title=${file}>${file}</span>` : nothing}
  </div>`;
}

function readings(artwork: Artwork) {
  const {
    data: { progress },
    css,
    options,
  } = artwork;
  const details = job(artwork);
  const heat = temperatures(artwork);
  if (details === nothing && !heat.length) return nothing;
  return html`<div class=${css("strip")} data-style=${options.style} data-layout=${options.layout}>
    ${details}
    ${
      heat.length
        ? html`<div class=${css("temperatures")} data-style=${options.style} data-layout=${options.layout}>${heat}</div>`
        : nothing
    }
    ${
      progress === undefined
        ? nothing
        : html`<div class=${css("progress")} role="progressbar"
          aria-label="Job progress" aria-valuenow=${progress} aria-valuemin="0" aria-valuemax="100">
          <span class=${css("meter")} style=${`width:${progress}%`}></span>
        </div>`
    }
  </div>`;
}

function logo(css: Artwork["css"]) {
  return html`<div class=${css("logo")}>
    <svg class=${css("mark")} viewBox="0 0 48 49" fill="none" aria-hidden="true" focusable="false">
      <path d="M24 20.01 25.913 23.427h-3.826Z" style="fill:var(--spectrum-red)"></path>
      <path d="M21.359 24.727h5.282l1.914 3.416h-9.11Z" style="fill:var(--spectrum-orange)"></path>
      <path d="M18.717 29.443h10.566l1.913 3.417H16.804Z" style="fill:var(--spectrum-yellow)"></path>
      <path d="M16.076 34.16h15.848l1.913 3.417H14.163Z" style="fill:var(--spectrum-green)"></path>
      <path d="M13.435 38.877h21.13l1.914 3.416H11.521Z" style="fill:var(--spectrum-blue)"></path>
      <path d="M10.793 43.593h26.414l1.913 3.417H8.88Z" style="fill:var(--spectrum-violet)"></path>
      <path d="M15.6 7.56H24v9.45ZM24 7.56h8.4L24 17.01Z" fill="currentColor"></path>
      <rect x="18.225" width="11.55" height="6.3" rx="1.68" fill="currentColor"></rect>
    </svg> Prism3D
  </div>`;
}

function printerIdentity(name: string | undefined, model: string | undefined, css: Artwork["css"]) {
  if (!name && !model) return nothing;
  return html`<div class=${css("printer")}>
    ${name ? html`<span class=${css("ellipsis")} title=${name}>${name}</span>` : nothing}
    ${model ? html`<span class=${css("ellipsis", "model")} title=${model}>${model}</span>` : nothing}
  </div>`;
}

function identity({ data: { name, model, status }, css }: Artwork) {
  const printer = printerIdentity(name, model, css);
  if (printer === nothing && !status) return nothing;
  return html`<div class=${css("identity")}>
    ${printer}
    ${
      status
        ? html`<span class=${css("status", "ellipsis")} ?data-with-printer=${printer !== nothing} title=${status}>${status}</span>`
        : nothing
    }
  </div>`;
}

/** Both consumers render the same facts and artwork, with their own publication-scoped classes. */
export function graphics(
  prefix: "printers-overlay" | "printers-streaming-overlays",
  data: OverlayData,
  options: OverlayOptions,
  media: TemplateResult | typeof nothing,
) {
  const css = (...parts: string[]) => parts.map((part) => `${prefix}-${part}`).join(" ");
  const artwork = {
    data: visibleData(data, options.fields),
    css,
    options,
    pill: options.style === "minimal" ? css("pill") : "",
  };
  const color = (hex: string, fallback: string) => (/^#[\da-f]{6}$/i.test(hex) ? hex : fallback);
  const palette = `--overlay-from:${color(options.from, "#63e6ce")};--overlay-to:${color(options.to, "#5598ff")};--overlay-opacity:${options.opacity}%`;
  return html`<div class=${`overlay-graphics ${css("graphics")}`} data-layout=${options.layout}>
    ${options.video ? media : nothing}
    <div class=${css("art")} data-style=${options.style} data-size=${options.size} style=${palette}>
      <div class=${css("header")}>
        ${identity(artwork)}
        ${options.logo ? logo(css) : nothing}
      </div>
      ${readings(artwork)}
    </div>
  </div>`;
}
