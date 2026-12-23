import { html, nothing } from "lit";
import { banner, button, heading, option, selectValue, slider, speed } from "./controls";
import { activeRender, type Clip, type Seconds, seconds } from "./library";
import type { Player, Trim } from "./video";

export type SaveAs = "copy" | "replace";

interface EditorControls {
  readonly player: Player;
  readonly clip: Clip;
  readonly url: string;
  readonly busy: boolean;
  readonly failed: boolean;
  readonly confirming: boolean;
  readonly confirm: (opener: EventTarget | null) => void;
  readonly submit: (format: SaveAs, body: FormData) => void;
}

const maxMusicBytes = 16 * 1024 * 1024;

function invalidTrack(file?: File) {
  return !!file && (!/\.(mp3|wav)$/i.test(file.name) || !file.size || file.size > maxMusicBytes);
}

export const renderFailed = "Could not start the render. Check your settings and try again.";

export class Editor {
  private start = 0;
  private end: Seconds | undefined;
  private speed = 1;
  private volume = 100;
  private music: File | undefined;
  private saveAs: SaveAs = "copy";

  constructor(private readonly redraw: () => void) {}

  private selection(controls: EditorControls) {
    // The browser can round up, but the server validates against the exact endpoint.
    const duration = controls.clip.duration ?? controls.player.duration;
    const end = this.end ?? duration;
    const trim = this.start >= 0 && this.start < end && end <= duration ? { start: this.start, end } : undefined;
    return { duration, end, trim };
  }

  canSubmit(controls: EditorControls) {
    return (
      !!this.selection(controls).trim && !controls.busy && !activeRender(controls.clip) && !invalidTrack(this.music)
    );
  }

  submit(controls: EditorControls) {
    const { trim } = this.selection(controls);
    if (!trim || !this.canSubmit(controls)) return;
    const body = new FormData();
    const { speed, volume, saveAs, music } = this;
    for (const [name, value] of Object.entries({ ...trim, speed, volume, replace: saveAs === "replace" })) {
      body.set(name, String(value));
    }
    if (music) body.set("music", music);
    controls.submit(saveAs, body);
  }

  private musicInput() {
    return html`<div class="printers-timelapses-music">
      <label class="printers-timelapses-field printers-timelapses-music-field">Music track
        <input type="file" accept=".mp3,.wav" class="printers-timelapses-music-input"
          aria-invalid=${invalidTrack(this.music) ? "true" : nothing} @change=${(event: Event) => {
            if (!(event.currentTarget instanceof HTMLInputElement)) return;
            this.music = event.currentTarget.files?.[0];
            this.redraw();
          }}>
      </label>
      ${
        this.music
          ? button(
              "Remove music",
              (event) => {
                const input = (event.currentTarget instanceof HTMLElement ? event.currentTarget : undefined)
                  ?.closest(".printers-timelapses-music")
                  ?.querySelector<HTMLInputElement>(".printers-timelapses-music-input");
                if (input) input.value = "";
                this.music = undefined;
                this.redraw();
              },
              { kind: "link" },
            )
          : nothing
      }
    </div>`;
  }

  private output(controls: EditorControls, trim?: Trim) {
    const replace = this.saveAs === "replace";
    return html`<section class="printers-timelapses-card printers-timelapses-output">
      <h2 class="printers-timelapses-subtitle">Output</h2>
      ${speed("Video speed", this.speed, (rate) => {
        this.speed = rate;
        this.redraw();
      })}
      ${this.musicInput()}
      ${
        invalidTrack(this.music)
          ? banner("Choose a nonempty MP3 or WAV up to 16 MiB.", "music_invalid")
          : html`<p class="printers-timelapses-muted">Optional · MP3 or WAV up to 16 MiB</p>`
      }
      ${slider("Volume", 100, this.volume, (volume) => {
        this.volume = volume;
        this.redraw();
      })}
      <label class="printers-timelapses-field">Save as
        <select class="printers-timelapses-select" data-tl-value=${this.saveAs} @change=${(event: Event) => {
          this.saveAs = selectValue(event) === "replace" ? "replace" : "copy";
          this.redraw();
        }}>
          ${option("copy", "New copy")}${option("replace", "Replace original")}
        </select>
      </label>
      ${
        trim
          ? html`<p class="printers-timelapses-muted" role="status" data-duration=${(trim.end - trim.start) / this.speed}>
              ${seconds((trim.end - trim.start) / this.speed)} · MP4 ·
              ${replace ? "Original kept until the render succeeds." : "Original stays available."}
            </p>`
          : nothing
      }
      ${controls.failed && !controls.confirming ? banner(renderFailed, "render_failed") : nothing}
      ${button(
        replace ? "Replace original" : "Render copy",
        (event) => {
          if (replace) controls.confirm(event.currentTarget);
          else this.submit(controls);
        },
        { disabled: !this.canSubmit(controls) },
      )}
    </section>`;
  }

  render(controls: EditorControls) {
    const { duration, end, trim } = this.selection(controls);
    const invalid = !!duration && !trim;
    const sliders = html`
      ${slider(
        "Start",
        duration,
        this.start,
        (start) => {
          this.start = start;
          this.redraw();
        },
        invalid,
      )}
      ${slider(
        "End",
        duration,
        end,
        (end) => {
          this.end = end;
          this.redraw();
        },
        invalid,
      )}
      ${!duration ? html`<p class="printers-timelapses-muted" role="status" data-result="waiting_for_metadata">Waiting for video duration…</p>` : nothing}
      ${invalid ? banner("Choose an end after the start and within the video.", "trim_invalid") : nothing}
    `;
    return html`${heading("Edit timelapse")}<div class="printers-timelapses-columns">
      ${controls.player.render(controls.clip, controls.url, trim, sliders)}
      ${this.output(controls, trim)}
    </div>`;
  }
}
