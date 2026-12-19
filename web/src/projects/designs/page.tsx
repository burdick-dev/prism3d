import { useState } from "react";
import { Banner, Button, PageHeader } from "../../ui";
import { type Design, DesignError, type DesignQueue, priorities, stages } from "../data/designs";
import { type DesignWrite, type Refresh, useDesignWrite } from "../data/use-designs";
import { DesignForm } from "./form";
import { reference, statuses } from "./list";
import type { Screen, Show } from "./navigation";
import { Reorder } from "./reorder";

type Props = { screen: Screen; show: Show; queue: DesignQueue; refresh: Refresh };

function needsRefresh(screen: Screen, status: number, stale: boolean) {
  if (status === 404 || status === 412) return true;
  // The editor compares personal fields and can preserve a draft. Reordering
  // and confirmation screens depend on the exact list the person saw.
  if (screen.kind === "edit") return false;
  if (status === 409) return true;
  return stale && "id" in screen && screen.kind !== "detail";
}

export function DesignPage({ screen, show, queue, refresh }: Props) {
  const [original] = useState(queue.revision);
  const write = useDesignWrite(queue, refresh);
  const error = write.error;
  const status = error instanceof DesignError ? error.status : 0;
  const item = "id" in screen ? queue.items.find((item) => item.id === screen.id) : undefined;
  const missing = "id" in screen && !item;
  if (missing && write.isPending) return <p role="status">Saving…</p>;
  if (missing || needsRefresh(screen, status, original !== queue.revision && write.isIdle)) {
    return (
      <section className="card project-panel">
        <Banner>My Designs changed. Refresh to see the current list before trying again.</Banner>
        <Button
          onClick={() => {
            void refresh();
            show({ kind: "list" });
          }}
        >
          Refresh My Designs
        </Button>
      </section>
    );
  }
  return (
    <>
      {error && (
        <Banner>{status === 409 ? "The list was refreshed. Check your edits and save again." : error.message}</Banner>
      )}
      {write.isPending && <p role="status">Saving…</p>}
      <div className="design-page" inert={write.isPending}>
        <Content screen={screen} item={item} queue={queue} write={write} show={show} />
      </div>
    </>
  );
}

type ContentProps = Omit<Props, "refresh"> & { item?: Design; write: DesignWrite };

function Content({ screen, item, queue, show, write }: ContentProps) {
  if (screen.kind === "choose") return <Choose show={show} />;
  if (screen.kind === "idea" || screen.kind === "link" || screen.kind === "edit") {
    return <DesignForm mode={screen.kind} item={item} show={show} write={write} />;
  }
  if (!item) return null;
  const props = { item, show, write };
  if (screen.kind === "detail") return <Detail {...props} />;
  if (screen.kind === "order")
    return <Reorder {...props} items={queue.items.filter((row) => row.status === "active")} />;
  if (screen.kind !== "list") return <Confirm {...props} action={screen.kind} />;
}

function Choose({ show }: { show: Show }) {
  return (
    <>
      <PageHeader title="Add to My Designs" />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">My Designs · Private</p>
          <h2>How do you want to start?</h2>
          <button
            type="button"
            className="design-choice"
            aria-label="Write an idea"
            id="idea"
            onClick={() => show({ kind: "idea" })}
          >
            Write an idea<small>A title and a note. No file required.</small>
          </button>
          <button
            type="button"
            className="design-choice"
            aria-label="Save a link"
            id="link"
            onClick={() => show({ kind: "link" })}
          >
            Save a link<small>Store the address as text. No preview or download.</small>
          </button>
          <Button variant="secondary" onClick={() => show({ kind: "list" })}>
            Cancel
          </Button>
        </section>
        <section className="card project-panel">
          <p className="project-label">Good to know</p>
          <h2>Only on your list</h2>
          <p>People who share a project with you can’t see your notes or priority.</p>
        </section>
      </div>
    </>
  );
}

export type ItemProps = { item: Design; show: Show; write: DesignWrite };

function Detail({ item, show, write }: ItemProps) {
  const { id, details, target, status } = item;
  const missing = target && "unavailable" in target;
  const edit = () => show({ kind: "edit", id });
  const resume = () =>
    write.mutate(
      { action: status === "completed" ? "reopen" : "resume", id },
      { onSuccess: () => show({ kind: "list" }) },
    );
  return (
    <>
      <PageHeader title={details.title} />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">My Designs · {statuses[status]}</p>
          <h2>{reference(target) ?? (details.source_url ? "Saved link" : "Personal design")}</h2>
          {missing && <p>This reference is no longer available. Your private notes are still here.</p>}
          {details.source_url && (
            <p className="design-fact">
              <span>Saved address</span>
              {details.source_url}
            </p>
          )}
          <div className="design-fact design-note">
            <span>Your note</span>
            {details.notes ?? "No note yet"}
          </div>
          <div className="project-chips">
            <Button id="edit-design" onClick={edit}>
              Edit details
            </Button>
            {missing && (
              <Button variant="secondary" onClick={() => write.mutate({ action: "link", id, target: null })}>
                Detach reference
              </Button>
            )}
          </div>
        </section>
        <section className="card project-panel">
          <p className="project-label">Private details</p>
          <h2>Your next step</h2>
          <button type="button" id="edit-stage" className="design-fact" onClick={edit}>
            <span>Stage</span>
            {stages[details.stage]}
          </button>
          <button type="button" id="edit-priority" className="design-fact" onClick={edit}>
            <span>Priority</span>
            {priorities[details.priority]}
          </button>
          <button type="button" id="edit-printer" className="design-fact" onClick={edit}>
            <span>Printer type</span>
            {details.printer_type ?? "Any compatible printer"}
          </button>
          <button type="button" id="edit-material" className="design-fact" onClick={edit}>
            <span>Material</span>
            {details.material ?? "No material preference"}
          </button>
          <div className="project-chips">
            {status === "active" ? (
              <>
                <Button variant="secondary" id="set_aside" onClick={() => show({ kind: "set_aside", id })}>
                  Set aside
                </Button>
                <Button variant="secondary" id="complete" onClick={() => show({ kind: "complete", id })}>
                  Complete
                </Button>
              </>
            ) : (
              !missing && <Button onClick={resume}>{status === "completed" ? "Reopen" : "Resume"}</Button>
            )}
            <Button className="danger" id="remove" onClick={() => show({ kind: "remove", id })}>
              Remove
            </Button>
          </div>
          <Button variant="secondary" onClick={() => show({ kind: "list" })}>
            Back to My Designs
          </Button>
        </section>
      </div>
    </>
  );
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

function Confirm({ item, show, write, action }: ItemProps & { action: keyof typeof confirmations }) {
  const [title, body, label] = confirmations[action];
  return (
    <>
      <PageHeader title={title} />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">My Designs · Private</p>
          <h2>{item.details.title}</h2>
          <p>{body}</p>
          <div className="project-chips">
            <Button
              className={action === "remove" ? "danger" : undefined}
              onClick={() => write.mutate({ action, id: item.id }, { onSuccess: () => show({ kind: "list" }) })}
            >
              {label}
            </Button>
            <Button variant="secondary" onClick={() => show({ kind: "detail", id: item.id }, action)}>
              Cancel
            </Button>
          </div>
        </section>
        <section className="card project-panel">
          <p className="project-label">Good to know</p>
          <h2>Only your list changes</h2>
          <p>No project is deleted, no file is copied and no shared request is cancelled.</p>
        </section>
      </div>
    </>
  );
}
