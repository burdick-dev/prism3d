import { useEffect, useState } from "react";
import { Button, PageHeader } from "../../ui";
import type { Design } from "../data/designs";
import type { ItemProps } from "./page";

function arrowStep(event: KeyboardEvent) {
  if ([event.altKey, event.ctrlKey, event.metaKey, event.shiftKey].some(Boolean)) return 0;
  if (event.key === "ArrowUp") return -1;
  if (event.key === "ArrowDown") return 1;
  return 0;
}

export function Reorder({ item, items, show, write }: ItemProps & { items: Design[] }) {
  const from = items.indexOf(item);
  const [position, setPosition] = useState(from);
  const ordered = items.filter((row) => row.id !== item.id);
  ordered.splice(position, 0, item);
  const back = () => show({ kind: "list" });
  function done() {
    if (position === from) return back();
    write.mutate({ action: "move", id: item.id, before: ordered[position + 1]?.id ?? null }, { onSuccess: back });
  }
  useEffect(() => {
    if (write.isPending) return;
    function move(event: KeyboardEvent) {
      const step = arrowStep(event);
      if (!step || !(event.target instanceof Element)) return;
      if (!event.target.closest(".design-workspace")) return;
      event.preventDefault();
      setPosition((current) => Math.min(items.length - 1, Math.max(0, current + step)));
    }
    window.addEventListener("keydown", move);
    return () => window.removeEventListener("keydown", move);
  }, [items.length, write.isPending]);
  return (
    <>
      <PageHeader title="Reorder My Designs" />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">Active · Manual order</p>
          <h2>Move {item.details.title}</h2>
          <p>Use the buttons or the arrow keys. Priority stays the same.</p>
          <div className="design-fact" role="status">
            <span>Current position</span>Position {position + 1} of {items.length}
          </div>
          <ol className="design-order">
            {ordered.map((row) => (
              <li key={row.id} aria-current={row.id === item.id ? "true" : undefined}>
                {row.details.title}
              </li>
            ))}
          </ol>
          <div className="project-chips">
            <Button variant="secondary" disabled={position === 0} onClick={() => setPosition(position - 1)}>
              Move up
            </Button>
            <Button
              variant="secondary"
              disabled={position === items.length - 1}
              onClick={() => setPosition(position + 1)}
            >
              Move down
            </Button>
          </div>
          <div className="project-chips">
            <Button onClick={done}>Done</Button>
            <Button variant="secondary" onClick={back}>
              Cancel
            </Button>
          </div>
        </section>
      </div>
    </>
  );
}
