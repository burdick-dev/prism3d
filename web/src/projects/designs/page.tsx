import { useState } from "react";
import { Banner, Button, PageHeader } from "../../ui";
import { type Design, DesignError, type DesignQueue } from "../data/designs";
import { type DesignWrite, type Refresh, useDesignWrite } from "../data/use-designs";
import { Detail, Linked } from "./detail";
import { DesignForm } from "./form";
import type { ItemScreen, Show, WorkScreen } from "./navigation";
import { Picker } from "./picker";
import { Reorder } from "./reorder";

type Props = { screen: WorkScreen; show: Show; queue: DesignQueue; refresh: Refresh };

function needsRefresh(screen: WorkScreen, status: number, stale: boolean) {
  // The editor compares personal fields and can preserve a draft. Reordering
  // and confirmation screens depend on the exact list the person saw.
  if (screen.kind === "edit") return [404, 412].includes(status);
  if ([404, 409, 412].includes(status)) return true;
  return stale && ["order", "set_aside", "complete", "remove", "relink"].includes(screen.kind);
}

export function DesignPage(props: Props) {
  const { screen, queue, refresh } = props;
  const [original] = useState(queue.revision);
  const write = useDesignWrite(queue, refresh);
  const status = write.error instanceof DesignError ? write.error.status : 0;
  const stale = original !== queue.revision && ["idle", "error"].includes(write.status);
  if (needsRefresh(screen, status, stale)) return <Changed {...props} />;
  return (
    <>
      <WriteFeedback write={write} status={status} />
      <div className="design-page" inert={write.isPending}>
        <Content {...props} write={write} />
      </div>
    </>
  );
}

function WriteFeedback({ write, status }: { write: DesignWrite; status: number }) {
  if (write.isPending) return <p role="status">Saving…</p>;
  if (!write.error) return null;
  return (
    <Banner>{status === 409 ? "The list was refreshed. Check your edits and save again." : write.error.message}</Banner>
  );
}

function Changed({ refresh, show }: Props) {
  function reload() {
    void refresh();
    show({ kind: "list" });
  }
  return (
    <section className="card project-panel">
      <Banner>My Designs changed. Refresh to see the current list before trying again.</Banner>
      <Button onClick={reload}>Refresh My Designs</Button>
    </section>
  );
}

function Content(props: Props & { write: DesignWrite }) {
  const { screen, show, queue, write } = props;
  if (!("id" in screen)) {
    if (screen.kind === "choose") return <Choose show={show} />;
    if (screen.kind === "pick") return <Picker queue={queue} show={show} write={write} projectId={screen.projectId} />;
    return (
      <DesignForm
        mode={screen.kind}
        show={show}
        write={write}
        bookmark={screen.kind === "link" ? screen.bookmark : undefined}
      />
    );
  }
  return <WorkItem {...props} screen={screen} />;
}

function WorkItem(props: Props & { screen: ItemScreen; write: DesignWrite }) {
  const { screen, show, queue, write } = props;
  const item = queue.items.find((item) => item.id === screen.id);
  if (!item) return <Changed {...props} />;
  if (screen.kind === "relink") return <Picker queue={queue} item={item} show={show} write={write} />;
  if (screen.kind === "linked") return <Linked item={item} show={show} write={write} />;
  return <ItemPage kind={screen.kind} queue={queue} item={item} show={show} write={write} />;
}

function ItemPage({
  kind,
  queue,
  ...props
}: ItemProps & { kind: Exclude<ItemScreen["kind"], "relink" | "linked">; queue: DesignQueue }) {
  if (kind === "detail") return <Detail {...props} />;
  if (kind === "edit") return <DesignForm mode="edit" {...props} />;
  if (kind === "order") return <Reorder {...props} items={queue.items.filter((row) => row.status === "active")} />;
  return <Confirm {...props} action={kind} />;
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
          <button
            type="button"
            className="design-choice"
            id="pick-design"
            aria-label="Choose from Library"
            onClick={() => show({ kind: "pick" })}
          >
            Choose from Library<small>Select a project, model, file revision or snapshot.</small>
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
