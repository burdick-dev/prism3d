import { html, nothing } from "lit";
import { button, heading, incomplete } from "./controls";
import { activeRender, type Clip, recorded, seconds, source } from "./library";
import type { Player } from "./video";

interface ViewerControls {
  readonly clip: Clip;
  readonly player: Player;
  readonly url: string;
  readonly edit: () => void;
  readonly remove: (opener: EventTarget | null) => void;
}

export function viewer({ clip, player, url, edit, remove }: ViewerControls) {
  const busy = !!activeRender(clip);
  return html`${heading(clip.name)}<div class="printers-timelapses-columns">
    ${player.render(clip, url)}
    <section class="printers-timelapses-card printers-timelapses-details">
      <h2 class="printers-timelapses-subtitle">Print details</h2>
      ${clip.incomplete ? incomplete() : nothing}
      <dl class="printers-timelapses-print-data">
        <dt class="printers-timelapses-muted">Printer</dt><dd class="printers-timelapses-print-value">${clip.printer_name}</dd>
        <dt class="printers-timelapses-muted">Source</dt><dd class="printers-timelapses-print-value">${source[clip.kind]}</dd>
        <dt class="printers-timelapses-muted">Recorded</dt><dd class="printers-timelapses-print-value">${recorded(clip)}</dd>
        <dt class="printers-timelapses-muted">Print layers</dt><dd class="printers-timelapses-print-value">${clip.layers ?? "Unknown"}</dd>
        <dt class="printers-timelapses-muted">Duration</dt><dd class="printers-timelapses-print-value">${clip.duration === null ? "Unknown" : seconds(clip.duration)}</dd>
      </dl>
      <div class="printers-timelapses-actions">
        <a class="printers-timelapses-button printers-timelapses-secondary printers-timelapses-link" href=${`${url}&download=true`} download>Download MP4</a>
        ${button("Edit timelapse", edit, { disabled: busy })}
      </div>
      ${busy ? nothing : button("Delete timelapse", (event) => remove(event.currentTarget), { kind: "danger-link" })}
    </section>
  </div>`;
}
