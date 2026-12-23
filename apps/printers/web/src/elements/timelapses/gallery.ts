import { html, nothing } from "lit";
import { type ClipActions, failure, noFrames, progress } from "./actions";
import { videoUrl } from "./api";
import { banner, button, incomplete } from "./controls";
import { activeRender, type Clip, type Library, type PendingClip, type PrinterId, seconds, source } from "./library";
import { videoSource } from "./video-sources";

interface GalleryControls {
  readonly actions: ClipActions;
  readonly apiBase: string;
  readonly filter: PrinterId;
  readonly setFilter: (id: PrinterId) => void;
  readonly open: (view: "watch" | "edit", clip: Clip) => void;
  readonly dialog: (type: "attach" | "delete", clip: Clip, opener: EventTarget | null) => void;
}

function details(clip: Clip) {
  const pieces = [clip.printer_name];
  if (clip.layers !== null) pieces.push(`${clip.layers} layers`);
  if (clip.duration !== null) pieces.push(seconds(clip.duration));
  return pieces.join(" · ");
}

function recording(clip: Clip, controls: GalleryControls) {
  const watch = () => controls.open("watch", clip);
  const render = activeRender(clip);
  return html`<article class="printers-timelapses-card printers-timelapses-recording" aria-label=${clip.name}
    data-tl-record=${clip.id} tabindex="-1">
    <button class="printers-timelapses-thumbnail" type="button" aria-label=${`Watch ${clip.name}`} data-tl-action="thumbnail" @click=${watch}>
      <video data-tl-thumbnail ${videoSource(`${videoUrl(controls.apiBase, clip)}#t=0.001`)} class="printers-timelapses-video printers-timelapses-thumbnail-video"
        aria-hidden="true" .muted=${true} playsinline preload="metadata"></video>
      <span class="printers-timelapses-thumbnail-play" aria-hidden="true">▶</span>
    </button>
    <div class="printers-timelapses-row">
      <h2 class="printers-timelapses-subtitle">${clip.name}</h2>
      <strong class="printers-timelapses-source">${source[clip.kind]}</strong>
    </div>
    <p class="printers-timelapses-muted">${details(clip)}</p>
    ${clip.incomplete ? incomplete() : nothing}
    ${
      clip.render?.state === "failed"
        ? html`<p class="printers-timelapses-error" role="status" data-result="render_failed">Render failed. ${failure(clip.render.error)} Edit to try again.</p>`
        : nothing
    }
    <div class="printers-timelapses-row">
      ${button("View print", watch, { kind: "secondary" })}
      ${render ? nothing : button("Edit", () => controls.open("edit", clip), { kind: "secondary" })}
    </div>
    ${render ? progress(clip, render, controls.actions) : nothing}
  </article>`;
}

function captureStatus(clip: PendingClip) {
  const { state } = clip;
  switch (state) {
    case "review":
      return html`<p class="printers-timelapses-muted" role="status" data-result="review">Check the recording before attaching it to this print.</p>`;
    case "capturing":
      return html`<p class="printers-timelapses-muted" role="status" data-result="capturing">Capturing${clip.layers !== null ? ` · ${clip.layers} layers` : ""}</p>`;
    case "processing":
      return html`<p class="printers-timelapses-muted" role="status" data-result="processing">Processing</p>`;
    case "failed":
      return noFrames(clip)
        ? html`<p class="printers-timelapses-error" role="status" data-result="no_frames">No frames recorded. Check layer reporting and the camera.</p>`
        : html`<p class="printers-timelapses-error" role="status" data-result="recording_failed">
            Recording failed. ${failure(clip.error) ?? "Check the printer and recording settings."}
          </p>`;
    default:
      return state satisfies never;
  }
}

function pending(clip: PendingClip, controls: GalleryControls) {
  const review = clip.state === "review";
  const failed = clip.state === "failed";
  const { actions, dialog } = controls;
  const retry = actions.state("retry", clip);
  return html`<article class="printers-timelapses-card printers-timelapses-row printers-timelapses-pending" aria-label=${clip.name}
    data-tl-record=${clip.id} tabindex="-1">
    <div>
      <h2 class="printers-timelapses-subtitle">${review ? "Recording not linked" : clip.name}</h2>
      <p class="printers-timelapses-muted">${clip.printer_name} · ${review ? clip.name : source[clip.kind]}</p>
      ${captureStatus(clip)}
      ${retry === "failed" ? banner("Could not retry this recording. Try again.", "retry_failed") : nothing}
    </div>
    ${
      review || failed
        ? html`<div class="printers-timelapses-actions">
            ${button("Delete timelapse", (event) => dialog("delete", clip, event.currentTarget), { kind: "danger-link" })}
            ${
              review
                ? button("Review files", (event) => dialog("attach", clip, event.currentTarget), { kind: "secondary" })
                : button("Retry", () => void actions.run({ type: "retry", clip }), {
                    disabled: retry === "pending" || noFrames(clip),
                  })
            }
          </div>`
        : nothing
    }
  </article>`;
}

export function gallery(library: Library, controls: GalleryControls) {
  const names = new Map(library.printers.map(({ id, name }) => [id, name]));
  for (const clip of library.clips) {
    if (!names.has(clip.printer_id)) names.set(clip.printer_id, clip.printer_name);
  }
  const active = names.has(controls.filter) ? controls.filter : "";
  const chips: readonly [PrinterId, string][] = [["", "All printers"], ...names];
  const shown = library.clips.filter((clip) => !active || clip.printer_id === active);
  return html`<fieldset class="printers-timelapses-chips" aria-label="Filter by printer">
      ${chips.map(
        ([id, name]) => html`
        <button class="printers-timelapses-button printers-timelapses-chip" type="button" aria-pressed=${active === id} @click=${() => controls.setFilter(id)}>${name}</button>
      `,
      )}
    </fieldset>
    ${
      shown.length === 0
        ? html`<div class="printers-timelapses-empty">
            <h2 class="printers-timelapses-subtitle">No timelapses yet</h2>
            <p class="printers-timelapses-muted">Choose how to record future prints in Capture settings.</p>
          </div>`
        : nothing
    }
    <div class="printers-timelapses-grid">
      ${shown.map((clip) => (clip.state === "ready" ? recording(clip, controls) : pending(clip, controls)))}
    </div>`;
}
