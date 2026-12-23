import { html, nothing } from "lit";
import { type Device, deviceLine, noDevices, pickIntro } from "../../settings/spoolman";
import { actions, alert, button, row } from "./card";

export function tailnetPicker(
  list: Device[],
  stale: boolean,
  problem: string | null,
  busy: boolean,
  add: (device: string) => void,
  done: () => void,
) {
  return html`<div class="filament-settings-fields">
    <p>${pickIntro}</p>
    ${stale ? alert("The tailnet devices may be out of date.") : nothing}
    ${
      list.length
        ? html`<div class="filament-settings-rows">
          ${list.map((device) =>
            row(
              device.name,
              device.addresses.join(", "),
              deviceLine(device),
              button(device.listed_as ? "Listed" : "Add", () => add(device.id), {
                secondary: true,
                disabled: busy || device.listed_as !== null,
                name: device.listed_as ? `${device.name} is listed` : `Add ${device.name}`,
              }),
            ),
          )}
        </div>`
        : html`<p class="filament-settings-quiet">${noDevices}</p>`
    }
    ${alert(problem)}
    ${actions(button("Done", done, { disabled: busy }))}
  </div>`;
}
