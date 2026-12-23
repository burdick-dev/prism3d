import { html, nothing } from "lit";
import { nozzleSize } from "../../fleet-data/details";
import type { Printer } from "../../fleet-data/printers";
import type { ConnectionPill } from "./connection-pill";

function nozzleSummary(printer: Printer) {
  return ["T1", "T2", "T3", "T4"]
    .flatMap((label) => {
      const diameter = printer.toolheads.find((head) => head.label === label)?.nozzle?.diameter;
      return diameter != null && diameter > 0 ? [`${label} ${nozzleSize(diameter)} mm`] : [];
    })
    .join(" · ");
}

function connectionDetails(printer: Printer) {
  const firmware = printer.details?.firmware_version;
  const mode = printer.details?.configured_mode;
  const sizes = nozzleSummary(printer);
  return html`<dl class="printers-card-connection-details">
    <dt class="printers-card-connection-term">Moonraker on your network</dt><dd class="printers-card-connection-value">Connected</dd>
    ${firmware ? html`<dt class="printers-card-connection-term">Firmware</dt><dd class="printers-card-connection-value">${firmware}</dd>` : nothing}
    ${sizes ? html`<dt class="printers-card-connection-term">Nozzles</dt><dd class="printers-card-connection-value">${sizes}</dd>` : nothing}
    ${mode ? html`<dt class="printers-card-connection-term">Mode set on the printer</dt><dd class="printers-card-connection-value">${mode === "cloud" ? "Cloud mode" : "LAN mode"}</dd>` : nothing}
  </dl>
  <p class="job-detail">${
    mode
      ? "The mode is a setting read from the printer. It does not show whether the printer is connected to Snapmaker Cloud. "
      : ""
  }Prism3D reads and controls this printer over your network only.</p>`;
}

export function u1Connection(printer: Printer | undefined, expanded: boolean, pill: ConnectionPill) {
  if (!expanded || printer?.model.id !== "snapmaker-u1" || printer.status !== "connected") return nothing;
  const firmware = printer.details?.firmware_version;
  return html`<div class="printers-card-u1-connection">
    ${pill.render({ key: printer.id, title: "Connection", label: "Moonraker · on your network", body: connectionDetails(printer) })}
    ${firmware ? html`<span class="printers-card-connection-pill">Firmware ${firmware}</span>` : nothing}
  </div>`;
}
