import { html, nothing, type ReactiveController, type ReactiveControllerHost } from "lit";
import type { ClipActions } from "./actions";
import { banner, button } from "./controls";
import { renderFailed } from "./editor";
import { focusTarget, identifyFocus } from "./focus";
import { type Clip, type RecordingId, recorded } from "./library";

export class DialogFocus implements ReactiveController {
  private opened: HTMLDialogElement | undefined;
  private opener: { readonly element: HTMLElement; readonly anchor: ReturnType<typeof identifyFocus> } | undefined;

  constructor(
    private readonly host: ReactiveControllerHost & HTMLElement,
    private readonly fallback: () => void,
  ) {
    host.addController(this);
  }

  remember(opener: EventTarget | null) {
    this.opener = opener instanceof HTMLElement ? { element: opener, anchor: identifyFocus(opener) } : undefined;
  }

  get active() {
    return this.opened !== undefined;
  }

  hostUpdated() {
    const next = this.host.querySelector<HTMLDialogElement>(".printers-timelapses-dialog") ?? undefined;
    if (next === this.opened) return;
    if (this.opened) {
      this.opened.close();
      if (!next) {
        this.restoreOpener();
        this.opener = undefined;
      }
    }
    this.opened = next;
    if (next) {
      next.showModal();
      next.querySelector<HTMLElement>("[data-tl-initial-focus]")?.focus();
    }
  }

  private restoreOpener() {
    const opener = this.opener;
    const target = opener?.anchor ? focusTarget(this.host, opener.anchor) : opener?.element;
    if (target?.isConnected) target.focus();
    if (!target || this.host.ownerDocument.activeElement !== target) this.fallback();
  }

  hostDisconnected() {
    this.opened?.close();
    this.opened = undefined;
    this.opener = undefined;
  }
}

type DialogType = "attach" | "delete" | "render";

export class ClipDialog {
  private choice: RecordingId | undefined;

  constructor(
    readonly type: DialogType,
    readonly openedFor: Clip,
  ) {}

  render(clip: Clip, id: string, actions: ClipActions, close: () => void, replace: () => void, redraw: () => void) {
    const state = actions.state(this.type, clip);
    const busy = state === "pending";
    if (this.type === "attach") return this.review(clip, id, state, close, actions, redraw);
    const deleting = this.type === "delete";
    const title = deleting ? "Delete timelapse?" : "Replace original?";
    const confirm = deleting ? "Delete" : "Replace";
    const working = deleting ? "Deleting…" : "Starting…";
    const detail = deleting
      ? `Permanently delete “${clip.name}” from Prism3D? This cannot be undone.`
      : `“${clip.name}” will be replaced when the render succeeds. This cannot be undone.`;
    const failure = deleting ? "Could not delete this timelapse. Try again." : renderFailed;
    const cancel = () => {
      if (!busy) close();
    };
    return html`<dialog role="alertdialog" aria-modal="true" aria-labelledby=${id}
      aria-describedby=${`${id}-detail`} class="printers-timelapses-dialog"
      @cancel=${(event: Event) => {
        event.preventDefault();
        cancel();
      }} @click=${(event: Event) => {
        if (event.target === event.currentTarget) cancel();
      }}>
      <div class="printers-timelapses-dialog-body">
        <h2 class="printers-timelapses-dialog-title" id=${id}>${title}</h2>
        <p class="printers-timelapses-muted" id=${`${id}-detail`}>${detail}</p>
        ${state === "failed" ? banner(failure, `${this.type}_failed`) : nothing}
        <div class="printers-timelapses-actions printers-timelapses-dialog-actions">
          <button type="button" class="printers-timelapses-button printers-timelapses-secondary" data-tl-initial-focus
            ?disabled=${busy} @click=${cancel}>Cancel</button>
          ${button(
            busy ? working : confirm,
            () => {
              if (deleting) {
                void actions.run({ type: "delete", clip }, (outcome) => {
                  if (outcome === "saved") close();
                });
              } else replace();
            },
            { kind: "danger", disabled: busy },
          )}
        </div>
      </div>
    </dialog>`;
  }

  private review(
    clip: Clip,
    id: string,
    state: ReturnType<ClipActions["state"]>,
    close: () => void,
    actions: ClipActions,
    redraw: () => void,
  ) {
    const busy = state === "pending";
    const single = clip.choices.length === 1;
    const choice = clip.choices.find(({ id }) => id === this.choice);
    return html`<dialog aria-labelledby=${id} class="printers-timelapses-dialog printers-timelapses-review"
      @cancel=${(event: Event) => {
        event.preventDefault();
        if (!busy) close();
      }}>
      <div class="printers-timelapses-dialog-body printers-timelapses-review-body">
        <h2 class="printers-timelapses-dialog-title" id=${id} tabindex="-1" data-tl-initial-focus>
          ${single ? "Review recording" : "Review recordings"}
        </h2>
        <strong>${single ? "Check that this file matches the print" : "Choose the matching file"}</strong>
        <p class="printers-timelapses-muted">${clip.printer_name} · ${clip.name} · ${recorded(clip)}</p>
        ${clip.choices.map(
          ({ id: choiceId, name }) => html`<label class="printers-timelapses-choice">
          <input type="radio" name=${id} .checked=${choiceId === choice?.id} ?disabled=${busy}
            @change=${() => {
              this.choice = choiceId;
              redraw();
            }}>
          ${name}
        </label>`,
        )}
        <p class="printers-timelapses-muted">No automatic match. Select a file to attach it.</p>
        ${
          state === "failed"
            ? banner("Could not attach the recording. Check the file and try again.", "attach_failed")
            : nothing
        }
        <div class="printers-timelapses-actions printers-timelapses-dialog-actions">
          ${button("Leave unlinked", close, { disabled: busy, kind: "secondary" })}
          ${button(
            "Attach to print",
            () => {
              if (choice) {
                void actions.run({ type: "attach", clip, choiceId: choice.id }, (result) => {
                  if (result === "saved") close();
                });
              }
            },
            { disabled: !choice || busy },
          )}
        </div>
      </div>
    </dialog>`;
  }
}
