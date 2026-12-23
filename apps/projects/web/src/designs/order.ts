import { html, nothing } from "lit";
import { backToList } from "./detail";
import { activeItems, type Editor } from "./editor";
import type { Design, DesignQueue } from "./model";
import { button, header, type ItemView, panels } from "./view";

export function reorder(view: ItemView, items: readonly Design[]) {
  const { item, actions, editor } = view;
  const from = items.indexOf(item);
  const { position } = editor;
  const ordered = items.filter((row) => row.id !== item.id);
  ordered.splice(position, 0, item);
  const back = () => actions.show({ kind: "list" });
  function done() {
    if (position === from) return back();
    actions.save({ action: "move", id: item.id, before: ordered[position + 1]?.id ?? null }, backToList);
  }
  function move(step: number) {
    adjust(editor, items.length, step);
    actions.render();
  }
  return html`${header("Reorder My Designs")}${panels(html`<section class="projects-my-designs-panel">
    <p class="projects-my-designs-label">Active · Manual order</p><h2 class="projects-my-designs-heading">Move ${item.details.title}</h2>
    <p class="projects-my-designs-copy">Use the buttons or the arrow keys. Priority stays the same.</p>
    <div class="projects-my-designs-fact" role="status"><span class="projects-my-designs-label">Current position</span>
      <span>Position ${position + 1} of ${items.length}</span>
    </div>
    <ol class="projects-my-designs-order">
      ${ordered.map((row) => html`<li class="projects-my-designs-order-row" aria-current=${row.id === item.id ? "true" : nothing}>${row.details.title}</li>`)}
    </ol>
    <div class="projects-my-designs-actions">
      ${button("Move up", () => move(-1), { tone: "secondary", disabled: position === 0 })}
      ${button("Move down", () => move(1), { tone: "secondary", disabled: position === items.length - 1 })}
    </div>
    <div class="projects-my-designs-actions">${button("Done", done)}${button("Cancel", back, { tone: "secondary" })}</div>
  </section>`)}`;
}

function adjust(editor: Editor, length: number, step: number) {
  editor.position = Math.min(length - 1, Math.max(0, editor.position + step));
}

export function handleOrderKey(event: KeyboardEvent, editor: Editor, queue: DesignQueue, render: () => void) {
  if (editor.screen.kind !== "order" || editor.stale(queue) || editor.write.status === "saving") return;
  if ([event.altKey, event.ctrlKey, event.metaKey, event.shiftKey].some(Boolean)) return;
  const step = event.key === "ArrowUp" ? -1 : event.key === "ArrowDown" ? 1 : 0;
  if (!step) return;
  event.preventDefault();
  adjust(editor, activeItems(queue).length, step);
  render();
}
