import { html, nothing } from "lit";
import { backToList, detail, linked } from "./detail";
import { activeItems, type Editor, itemOnScreen } from "./editor";
import { designForm } from "./form";
import type { DesignQueue } from "./model";
import { reorder } from "./order";
import { picker } from "./picker";
import type { DesignReads } from "./reads";
import { type Actions, button, guidance, header, type ItemView, notice, panels } from "./view";

interface PageView {
  readonly queue: DesignQueue;
  readonly editor: Editor;
  readonly actions: Actions;
  readonly reads: DesignReads;
  readonly page: Document;
}

export function designPage(view: PageView) {
  const { editor, queue, actions } = view;
  const { screen, write } = editor;
  const item = itemOnScreen(screen, queue);
  if (editor.stale(queue) || ("id" in screen && !item)) return changed(actions);
  const feedback =
    write.status === "failed"
      ? notice(
          editor.errorStatus === 409 ? "The list was refreshed. Check your edits and save again." : write.error.message,
          `design-write-${editor.errorStatus}`,
        )
      : nothing;
  return html`${write.status === "saving" ? html`<p role="status">Saving…</p>` : feedback}
    <div class="projects-my-designs-page" .inert=${write.status === "saving"}>${item ? itemPage({ ...view, item }) : newDesign(view)}</div>`;
}

function changed(actions: Actions) {
  return html`<section class="projects-my-designs-panel">
    ${notice("My Designs changed. Refresh to see the current list before trying again.", "designs-changed")}
    ${button("Refresh My Designs", () => {
      actions.show({ kind: "list" });
      actions.refresh();
    })}
  </section>`;
}

function newDesign(view: PageView) {
  const { editor, actions } = view;
  const { screen } = editor;
  if (screen.kind === "choose") return choose(actions);
  if (screen.kind === "pick") return picker(view);
  if (screen.kind === "idea") return designForm({ mode: "idea", editor, actions });
  if (screen.kind === "link") return designForm({ mode: "link", editor, actions, bookmark: screen.bookmark });
  return nothing;
}

function itemPage(view: PageView & ItemView) {
  const { queue, editor, reads } = view;
  const { screen } = editor;
  const ref = { ...view, reference: reads.reference.value, retry: () => reads.reference.retry() };
  if (screen.kind === "detail") return detail(ref);
  if (screen.kind === "linked") return linked(ref);
  if (screen.kind === "relink") return picker(view);
  if (screen.kind === "order") return reorder(view, activeItems(queue));
  if (screen.kind === "edit") return designForm({ ...view, mode: "edit" });
  if (screen.kind === "set_aside" || screen.kind === "complete" || screen.kind === "remove")
    return confirm(view, screen.kind);
  return nothing;
}

const starts = [
  ["idea", "idea", "Write an idea", "A title and a note. No file required."],
  ["link", "link", "Save a link", "Store the address as text. No preview or download."],
  ["pick", "pick-design", "Choose from Library", "Select a project, model, file revision or snapshot."],
] as const;

function choose(actions: Actions) {
  return html`${header("Add to My Designs")}${panels(
    html`<section class="projects-my-designs-panel">
      <p class="projects-my-designs-label">My Designs · Private</p><h2 class="projects-my-designs-heading">How do you want to start?</h2>
      ${starts.map(
        ([kind, key, label, help]) => html`<button type="button" class="projects-my-designs-choice"
        aria-label=${label} id=${actions.id(key)} @click=${() => actions.show({ kind })}>
        ${label}<small class="projects-my-designs-choice-help">${help}</small></button>`,
      )}
      ${button("Cancel", () => actions.show({ kind: "list" }), { tone: "secondary" })}
    </section>`,
    guidance("Only on your list", "People who share a project with you can’t see your notes or priority."),
  )}`;
}

const confirmations = {
  set_aside: [
    "Set this design aside?",
    "Keep your note, reference and progress. Resume whenever you like.",
    "Set aside",
  ],
  complete: ["Complete this design?", "Move it to Completed. You can reopen it later.", "Complete"],
  remove: [
    "Remove from My Designs?",
    "Remove the personal item and its notes. The Library project and every file stay available.",
    "Remove",
  ],
} as const;

function confirm({ item, actions }: ItemView, action: keyof typeof confirmations) {
  const [title, body, label] = confirmations[action];
  return html`${header(title)}${panels(
    html`<section class="projects-my-designs-panel">
      <p class="projects-my-designs-label">My Designs · Private</p><h2 class="projects-my-designs-heading">${item.details.title}</h2>
      <p class="projects-my-designs-copy">${body}</p>
      <div class="projects-my-designs-actions">
        ${button(label, () => actions.save({ action, id: item.id }, backToList), action === "remove" ? { tone: "danger" } : {})}
        ${button("Cancel", () => actions.show({ kind: "detail", id: item.id }, action), { tone: "secondary" })}
      </div>
    </section>`,
    guidance("Only your list changes", "No project is deleted, no file is copied and no shared request is cancelled."),
  )}`;
}
