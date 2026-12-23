import { html, nothing } from "lit";
import { type ActionContext, ClipActions, canDelete, progress } from "./actions";
import { publicHref, videoUrl } from "./api";
import { banner, heading } from "./controls";
import { ClipDialog, type DialogFocus } from "./dialogs";
import { Editor, type SaveAs } from "./editor";
import { gallery } from "./gallery";
import { activeRender, type Clip, type Library, type PrinterId } from "./library";
import { Player } from "./video";
import { viewer } from "./viewer";

type Panel =
  | { readonly view: "watch"; readonly clip: Clip; readonly player: Player }
  | { readonly view: "edit"; readonly clip: Clip; readonly player: Player; readonly editor: Editor }
  | { readonly view: SaveAs; readonly clip: Clip; readonly before: Library };

function findClip(library: Library, clip: Clip) {
  return library.clips.find(({ id, revision }) => id === clip.id && revision === clip.revision);
}

function dialogClip(dialog: ClipDialog, library: Library, panel: Panel | undefined) {
  const clip = findClip(library, dialog.openedFor);
  if (!clip || clip.state !== dialog.openedFor.state) return undefined;
  if (dialog.type === "attach") return clip.state === "review" ? clip : undefined;
  if (dialog.type === "delete") return canDelete(clip) ? clip : undefined;
  return panel?.view === "edit" && !activeRender(clip) ? clip : undefined;
}

export class ClipBrowser {
  private readonly actions: ClipActions;
  private filter: PrinterId = "";
  private panel: Panel | undefined;
  private modal: ClipDialog | undefined;
  private changed = false;
  private lastLibrary: Library | undefined;

  constructor(
    private readonly context: ActionContext,
    private readonly focus: DialogFocus,
    private readonly focusRoute: () => void,
    private readonly refresh: () => void,
  ) {
    this.actions = new ClipActions(context);
  }

  reset() {
    this.actions.reset();
  }

  reconcile(library: Library) {
    if (this.lastLibrary === library) return;
    this.lastLibrary = library;
    this.actions.prune(library);
    const panel = this.panel;
    const clip = panel && findClip(library, panel.clip);
    if (panel) {
      if (panel.view === "edit" || panel.view === "watch") {
        if (clip?.state !== "ready") this.navigate(undefined, true);
      } else if (clip?.state !== "ready" || (!activeRender(clip) && panel.before !== library)) {
        this.navigate();
      }
    }
    if (this.modal && !dialogClip(this.modal, library, this.panel)) this.modal = undefined;
  }

  private navigate(panel?: Panel, changed = false) {
    this.panel = panel;
    this.modal = undefined;
    this.changed = changed;
    this.focusRoute();
  }

  private open(view: "watch" | "edit", clip: Clip) {
    const player = new Player(this.context.redraw, this.refresh);
    if (view === "edit") this.actions.clear("render", clip);
    this.navigate(
      view === "edit" ? { view, clip, player, editor: new Editor(this.context.redraw) } : { view, clip, player },
    );
  }

  private openDialog(type: ClipDialog["type"], clip: Clip, opener: EventTarget | null) {
    this.actions.clear(type, clip);
    this.focus.remember(opener);
    this.modal = new ClipDialog(type, clip);
    this.context.redraw();
  }

  private closeDialog(modal: ClipDialog) {
    if (this.modal !== modal) return;
    this.actions.clear(modal.type, modal.openedFor);
    this.modal = undefined;
    // A deleted clip will no longer have a focusable opener.
    if (modal.type === "delete" && this.lastLibrary && !findClip(this.lastLibrary, modal.openedFor)) {
      this.focusRoute();
    }
    this.context.redraw();
  }

  private editorControls(panel: Extract<Panel, { view: "edit" }>, clip: Clip, url: string, library: Library) {
    const action = this.actions.state("render", clip);
    return {
      player: panel.player,
      clip,
      url,
      busy: action === "pending",
      failed: action === "failed",
      confirming: this.modal?.type === "render",
      confirm: (opener: EventTarget | null) => this.openDialog("render", clip, opener),
      submit: (view: SaveAs, body: FormData) => {
        void this.actions.run({ type: "render", clip, body }, (outcome) => {
          if (this.panel !== panel) return;
          if (outcome === "conflict") this.navigate(undefined, true);
          else this.navigate({ view, clip, before: library });
          if (this.lastLibrary) {
            // The runtime starts readback when the mutation settles; it may already have arrived.
            const latest = this.lastLibrary;
            this.lastLibrary = undefined;
            this.reconcile(latest);
          }
        });
      },
    };
  }

  private panelContent(panel: Panel, clip: Clip, apiBase: string, library: Library) {
    const url = videoUrl(apiBase, clip);
    if (panel.view === "edit") return panel.editor.render(this.editorControls(panel, clip, url, library));
    if (panel.view === "watch") {
      return viewer({
        clip,
        url,
        player: panel.player,
        edit: () => this.open("edit", clip),
        remove: (opener) => this.openDialog("delete", clip, opener),
      });
    }
    return html`
      ${heading(panel.view === "copy" ? "Rendering a copy" : "Replacing original")}
      <section class="printers-timelapses-card printers-timelapses-render">
        <h2 class="printers-timelapses-subtitle">${clip.name}</h2>
        ${progress(clip, activeRender(clip), this.actions, () => {
          if (this.panel === panel) this.navigate();
        })}
      </section>`;
  }

  private modalContent(library: Library, apiBase: string, id: string) {
    const modal = this.modal;
    const clip = modal && dialogClip(modal, library, this.panel);
    if (!modal || !clip) return nothing;
    return modal.render(
      clip,
      id,
      this.actions,
      () => this.closeDialog(modal),
      () => {
        const panel = this.panel;
        if (panel?.view === "edit")
          panel.editor.submit(this.editorControls(panel, clip, videoUrl(apiBase, clip), library));
      },
      this.context.redraw,
    );
  }

  render(library: Library, apiBase: string, id: string) {
    const runtime = this.context.runtime;
    const panel = this.panel;
    const clip = panel && findClip(library, panel.clip);
    const content =
      panel && clip
        ? html`<button type="button" class="printers-timelapses-back" aria-label="Timelapses" @click=${() => this.navigate()}>← Timelapses</button>
            ${this.panelContent(panel, clip, apiBase, library)}`
        : html`
            <p class="printers-timelapses-back"><a class="printers-timelapses-back-link" href=${publicHref(runtime, "/")}>Printers</a> / Timelapses</p>
            ${heading("Timelapses", html`<a class="printers-timelapses-button printers-timelapses-secondary printers-timelapses-link" href=${publicHref(runtime, "/timelapses?view=settings")}>Capture settings</a>`)}
            ${this.changed ? banner("This timelapse changed. Review the latest recording before editing.", "clip_changed") : nothing}
            ${gallery(library, {
              actions: this.actions,
              apiBase,
              filter: this.filter,
              setFilter: (id) => {
                this.filter = id;
                this.context.redraw();
              },
              open: (view, clip) => this.open(view, clip),
              dialog: (type, clip, opener) => this.openDialog(type, clip, opener),
            })}
          `;
    return html`${content}${this.modalContent(library, apiBase, id)}`;
  }
}
