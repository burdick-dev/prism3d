import { html, nothing, type TemplateResult } from "lit";
import { learnMore, settingHelp } from "../../../../../../shared/web/src/help/controls";
import { settingsHelp } from "../../../manifest.json";
import {
  type CameraPreferences,
  cameraFeedLimits,
  cameraFrameRates,
  cameraModes,
  cameraSnapshotIntervals,
  type FleetLayout,
  type FleetPreference,
  fleetLayouts,
  type Policy,
  thresholds,
} from "../../settings/preferences";
import { settingsHeading } from "../../settings/view";

type Content = TemplateResult | typeof nothing;

function choices<T extends string>(entries: Record<T, string>) {
  return Object.entries(entries).map(([id, label]) => html`<option value=${id}>${label}</option>`);
}

function numberChoices(values: readonly number[], label: (n: number) => string | number) {
  return values.map((n) => html`<option value=${n}>${label(n)}</option>`);
}

function settingSelect(
  label: string,
  current: string | number,
  options: TemplateResult[],
  change: (value: string) => void,
  disabled: boolean,
  hint?: string,
) {
  return html`<label class="printers-settings-row">${label}<select class="printers-settings-select"
    aria-describedby=${hint ?? nothing}
    data-current=${current}
    ?disabled=${disabled}
    @change=${(e: Event) => {
      if (e.currentTarget instanceof HTMLSelectElement) change(e.currentTarget.value);
    }}
  >${options}</select></label>`;
}

export function syncSelects(root: HTMLElement) {
  // Set controlled selections after the options exist, including newly revealed controls.
  for (const select of root.querySelectorAll<HTMLSelectElement>("select[data-current]")) {
    const value = select.dataset["current"];
    if (value !== undefined && select.value !== value) select.value = value;
  }
}

const help =
  "Choose the layout for your next visit to Printers. Switching views in the fleet won’t change this default.";

export function fleetDialog(
  id: string,
  pending: boolean,
  feedback: Content,
  choose: (layout: FleetLayout) => void,
  close: () => void,
) {
  return html`<dialog class="dialog printers-settings-dialog fleet-default-dialog" aria-labelledby=${id}
    @cancel=${(e: Event) => {
      e.preventDefault();
      close();
    }}>
    <div class="dialog-body printers-settings-dialog-body">
      <h2 id=${id} class="printers-settings-dialog-title" tabindex="-1" data-modal-focus="default">Default view</h2>
      <p>Choose the view a new visit starts in. Cards, Compact and Cameras are always available on Printers,
        and switching there won’t change this default.</p>
      ${feedback}
      <div class="fleet-default-options printers-settings-options">${(Object.keys(fleetLayouts) as FleetLayout[]).map(
        (layout) => html`
        <button type="button" class="printers-settings-option" ?disabled=${pending} @click=${() => choose(layout)}>
          ${fleetLayouts[layout]}
        </button>`,
      )}</div>
      <button type="button" class="secondary fleet-default-cancel printers-settings-cancel" ?disabled=${pending}
        @click=${close}>Cancel</button>
    </div>
  </dialog>`;
}

export function fleetControls(id: string, current: FleetPreference, pending: boolean, open: (e: Event) => void) {
  const label = fleetLayouts[current.layout];
  return html`<div class="fleet-default-row printers-settings-row"><span>Default view</span>
    ${settingHelp("Default view", help)}
    <button type="button" data-modal-opener class="fleet-default-trigger printers-settings-trigger" aria-haspopup="dialog"
      aria-label=${`Default view: ${label}`} aria-describedby=${`${id}-help`}
      ?disabled=${pending} @click=${open}>
      ${label}
      <svg class="printers-settings-chevron" viewBox="0 0 16 16" aria-hidden="true" focusable="false"><path d="m4 6 4 4 4-4"></path></svg>
    </button>
  </div>
  <p class="hint fleet-default-help printers-settings-help" id=${`${id}-help`}>${help}</p>`;
}

const cardTitles = {
  "fleet-display": "Fleet display",
  "cameras-view": "Cameras view",
  "print-history": "Print history",
};

export function card(
  bookmark: keyof typeof cardTitles,
  scope: "Your profile" | "Workshop",
  id: string,
  content: Content,
  css = "printer-settings",
) {
  return html`<section class=${`settings-card settings-page-card ${css}`} aria-labelledby=${id} id=${bookmark} tabindex="-1">
    ${settingsHeading(cardTitles[bookmark], scope, id)}
    ${learnMore(settingsHelp[bookmark])}
    ${content}
  </section>`;
}

export function cameraControls(
  current: CameraPreferences,
  id: string,
  disabled: boolean,
  edit: (patch: Partial<CameraPreferences>) => void,
) {
  const modes = settingSelect(
    "Live feeds",
    current.liveFeeds,
    choices(cameraModes),
    (value) => edit({ liveFeeds: value as CameraPreferences["liveFeeds"] }),
    disabled,
    `${id}-help`,
  );
  const rate = settingSelect(
    "Maximum frame rate",
    current.maxFps,
    numberChoices(cameraFrameRates, (fps) => (fps ? `${fps} fps` : "Original")),
    (value) => edit({ maxFps: Number(value) }),
    disabled,
    `${id}-fps`,
  );
  return html`<div class="printer-settings-controls printers-settings-controls">
    ${modes}${rate}
    <p class="hint" id=${`${id}-fps`}>Limits each live feed across all printer views without affecting snapshot refresh
      or other viewers. With a limit, RTSP and WebRTC feeds show only key frames, so the actual frame rate may be lower.</p>
    ${
      current.liveFeeds === "limited"
        ? html`
      ${settingSelect(
        "Maximum live feeds",
        current.maxLiveFeeds,
        numberChoices(cameraFeedLimits, (n) => n),
        (value) => edit({ maxLiveFeeds: Number(value) }),
        disabled,
      )}
      ${settingSelect(
        "Refresh other tiles every",
        current.snapshotIntervalSeconds,
        numberChoices(cameraSnapshotIntervals, (seconds) => `${seconds} seconds`),
        (value) => edit({ snapshotIntervalSeconds: Number(value) }),
        disabled,
      )}
    `
        : nothing
    }
    <div class="camera-view-toggle printers-settings-row">
      <span id=${`${id}-show`}>Show printers without a camera</span>
      <button type="button" class="switch printers-settings-switch" role="switch" aria-checked=${current.showWithoutCamera ? "true" : "false"}
        aria-labelledby=${`${id}-show`} ?disabled=${disabled}
        @click=${() => edit({ showWithoutCamera: !current.showWithoutCamera })}></button>
    </div>
  </div>
  <p class="hint printer-settings-help printers-settings-help" id=${`${id}-help`}>Live feeds: All open tiles, A set number, or Paused until
    played. With a set number, tiles over the limit show a snapshot. Collapsing a tile always stops its feed.</p>`;
}

export function policyControls(id: string, current: Policy, busy: boolean, change: (value: string) => void) {
  return html`<div class="printer-settings-controls printers-settings-controls">
    ${settingSelect("Record a print at", current.threshold, choices(thresholds), change, busy, `${id}-help`)}
  </div>
  <p class="hint printer-settings-help printers-settings-help" id=${`${id}-help`}>Applies to new jobs only. First filament flow requires
    measured extrusion from Moonraker, not heating or estimates. For Bambu or PrusaLink printers, choose printer
    acceptance or successful completion.</p>`;
}

export function overlayShortcut(href: string, navigate: (href: string) => void) {
  return html`<section class="settings-card settings-page-card" aria-label="Streaming overlays" id="streaming-overlays" tabindex="-1">
    ${settingsHeading("Streaming overlays", "Workshop", undefined, "Share one printer’s camera and selected details with OBS.")}
    ${learnMore(settingsHelp["streaming-overlays"])}
    <a class="streaming-settings-link printers-settings-link" href=${href} @click=${(e: MouseEvent) => {
      if (e.button || e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) return;
      e.preventDefault();
      navigate(href);
    }}>Open streaming overlays</a>
  </section>`;
}
