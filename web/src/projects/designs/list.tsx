import { type ReactNode, useId } from "react";
import { Button } from "../../ui";
import { type Design, priorities, stages } from "../data/designs";
import type { Show } from "./navigation";

type ListProps = { items: Design[]; show: Show; browse: ReactNode; verify: () => void };

export const statuses = { active: "Active", set_aside: "Set aside", completed: "Completed" };

export function unavailable(target: Design["target"]) {
  return target !== null && "unavailable" in target;
}

function openLabel({ status, target }: Design) {
  return status === "active" && !unavailable(target) ? "Resume" : "View details";
}

export function reference(target: Design["target"]) {
  if (!target) return null;
  if ("unavailable" in target) return "Reference unavailable";
  return libraryLabel(target);
}

function libraryLabel(target: Exclude<Design["target"], null | { unavailable: true }>) {
  if (target.model_id) return "Library model";
  if (target.revision_id) return "Library revision";
  if (target.snapshot_id) return "Library snapshot";
  return "Library project";
}

export function DesignList({ items, show, browse, verify }: ListProps) {
  const actions = (
    <div className="project-chips">
      <Button id="add-design" onClick={() => show({ kind: "choose" })}>
        Add a design
      </Button>
      {browse}
    </div>
  );
  if (items.length === 0) {
    return (
      <section className="card project-panel">
        <p className="project-label">Only you · 0 active</p>
        <h2>What would you like to make?</h2>
        <p>Start with a thought or keep a link for later. You don’t need a file yet.</p>
        {actions}
      </section>
    );
  }
  return (
    <>
      <section className="card project-panel design-intro">
        <p className="project-label">Only you</p>
        <h2>Your work</h2>
        <p>Order items manually. Changing priority never moves them. Notes and progress are private.</p>
        {actions}
      </section>
      <div className="design-list">
        {(["active", "set_aside", "completed"] as const).map((status) => {
          const group = items.filter((item) => item.status === status);
          return group.map((item) => (
            <Card
              key={item.id}
              item={item}
              reorder={status === "active" && group.length > 1}
              show={show}
              verify={verify}
            />
          ));
        })}
      </div>
    </>
  );
}

function Card({ item, reorder, show, verify }: { item: Design; reorder: boolean; show: Show; verify: () => void }) {
  const title = useId();
  const { id, details, target, status } = item;
  const label = reference(target);
  function open() {
    if (target) verify();
    show({ kind: "detail", id });
  }
  return (
    <article className="card project-panel" aria-labelledby={title}>
      <p className="project-label">My Designs · {statuses[status]}</p>
      <h2 id={title}>{details.title}</h2>
      {label && <p>{label}</p>}
      <div className="design-fact">
        <span>Stage</span>
        {stages[details.stage]}
      </div>
      <div className="design-fact">
        <span>Priority</span>
        {priorities[details.priority]}
      </div>
      {details.notes && <p className="design-excerpt">{details.notes}</p>}
      <div className="project-chips">
        <Button id={`open-${id}`} onClick={open}>
          {openLabel(item)}
        </Button>
        {reorder && (
          <Button variant="secondary" id={`order-${id}`} onClick={() => show({ kind: "order", id })}>
            Reorder
          </Button>
        )}
      </div>
    </article>
  );
}
