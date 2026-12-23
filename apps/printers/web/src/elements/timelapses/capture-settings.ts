import { html, nothing } from "lit";
import type { ActionContext } from "./actions";
import { changeCapture } from "./api";
import { banner, button, option, selectValue } from "./controls";
import { isMode, type Mode, type Printer, type PrinterId, type Setting } from "./library";

type Save =
  | { readonly status: "idle" | "pending" | "conflict" | "failed" | "saved" }
  | { readonly status: "verify"; readonly previous: "saved" | "conflict" };

function captureMode(printer: Printer, mode: Mode, disabled: boolean, change: (mode: Mode) => void) {
  return html`<label class="printers-timelapses-mode">
    ${printer.name}
    <select class="printers-timelapses-select" data-tl-value=${mode} data-tl-printer=${printer.id}
      ?disabled=${disabled} @change=${(event: Event) => {
        const next = selectValue(event);
        if (isMode(next)) change(next);
      }}>
      ${option("off", "Off")}
      ${option("layers", "Layer capture")}
      ${printer.bambu ? option("bambu", "Import Bambu video") : nothing}
    </select>
  </label>`;
}

export class CaptureSettings {
  private readonly draft = new Map<PrinterId, Setting>();
  private save: Save = { status: "idle" };

  constructor(
    private readonly context: ActionContext,
    private readonly current: () => boolean,
  ) {}

  reconcile(printers: readonly Printer[]) {
    if (this.save.status === "pending" || !this.draft.size) return;
    const modes = new Map(printers.map(({ id, mode }) => [id, mode]));
    const changes = [...this.draft.values()];
    if (changes.some(({ id, expected }) => modes.get(id) !== expected)) {
      this.draft.clear();
      this.save = { status: "conflict" };
    }
  }

  private edit({ id, mode: expected }: Printer, mode: Mode) {
    this.save = { status: "idle" };
    if (mode === expected) this.draft.delete(id);
    else this.draft.set(id, { id, mode, expected });
    this.context.redraw();
  }

  private async apply(change: Parameters<typeof changeCapture.write>[0]) {
    if (!this.current() || this.save.status === "pending") return;
    this.save = { status: "pending" };
    this.context.redraw();
    try {
      const result = await this.context.runtime.mutate(changeCapture, change);
      if (!this.current()) return;
      if (result.status === "failed") this.save = result;
      else {
        this.draft.clear();
        this.save =
          "answer" in result ? { status: result.status } : result.status === "verify" ? result : { status: "idle" };
      }
    } catch {
      if (this.current()) this.save = { status: "failed" };
    } finally {
      this.context.redraw();
    }
  }

  get checking() {
    return this.save.status === "pending" || this.save.status === "verify";
  }

  private feedback() {
    switch (this.save.status) {
      case "conflict":
        return banner(
          "Capture settings changed. Review the current modes and make your changes again.",
          "settings_changed",
        );
      case "failed":
        return banner("Could not save capture settings. Try again.", "settings_failed");
      case "saved":
        return html`<p class="printers-timelapses-muted" role="status" data-result="settings_saved">Capture settings saved.</p>`;
      case "verify": {
        const { previous } = this.save;
        return banner(
          "Could not confirm the current capture settings. Reload before making changes.",
          "settings_unverified",
          button("Reload", () => void this.apply({ type: "verify", previous }), { kind: "secondary" }),
        );
      }
      case "idle":
      case "pending":
        return nothing;
      default:
        this.save satisfies never;
        return nothing;
    }
  }

  render(printers: readonly Printer[], stale: boolean) {
    const disabled = stale || this.checking;
    return html`<section class="printers-timelapses-card printers-timelapses-settings">
      <h2 class="printers-timelapses-subtitle">Recording by printer</h2>
      <p class="printers-timelapses-muted">Off by default. Changes apply to new prints only.</p>
      ${printers.length === 0 ? html`<p class="printers-timelapses-muted">Add a printer to set up recording.</p>` : nothing}
      ${printers.map((printer) =>
        captureMode(printer, this.draft.get(printer.id)?.mode ?? printer.mode, disabled, (mode) =>
          this.edit(printer, mode),
        ),
      )}
      <p class="printers-timelapses-muted">For Bambu video, turn on recording in the slicer first. Import does not start or modify a print.</p>
      <p class="printers-timelapses-muted">Layer capture needs reported layer numbers and a shared camera. For a discovered Moonraker camera, set a manual camera URL or an explicit snapshot URL.</p>
      ${this.feedback()}
      ${button(
        this.save.status === "pending" ? "Saving…" : "Apply to new prints",
        () => {
          if (!disabled && this.draft.size) void this.apply({ type: "save", printers: [...this.draft.values()] });
        },
        { disabled: disabled || !this.draft.size },
      )}
    </section>`;
  }
}
