import { Button, PageHeader } from "../../ui";
import { type Design, priorities, stages } from "../data/designs";
import { denied, useReference } from "../data/use-references";
import { statuses } from "./list";
import type { ItemProps } from "./page";
import { OpenProject, ReadFailure, Selection } from "./selection";

export function Detail(props: ItemProps) {
  const { item, show } = props;
  const { id, details, target } = item;
  const query = useReference(target);
  const edit = () => show({ kind: "edit", id });
  return (
    <>
      <PageHeader title={details.title} />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">My Designs · {statuses[item.status]}</p>
          <Reference item={item} query={query} />
          <div className="design-fact design-note">
            <span>Your note</span>
            {details.notes ?? "No note yet"}
          </div>
          <div className="project-chips">
            <Button id="edit-design" onClick={edit}>
              Edit details
            </Button>
            <Button variant="secondary" id="link-design" onClick={() => show({ kind: "relink", id })}>
              {target ? "Change reference" : "Link to Library"}
            </Button>
            {target && (
              <Button variant="secondary" onClick={() => props.write.mutate({ action: "link", id, target: null })}>
                Detach reference
              </Button>
            )}
          </div>
        </section>
        <section className="card project-panel">
          <p className="project-label">Private details</p>
          <h2>Your next step</h2>
          <PersonalFields details={details} edit={edit} />
          <div className="project-chips">
            <Lifecycle {...props} verified={query.isSuccess} />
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

function PersonalFields({ details, edit }: { details: Design["details"]; edit: () => void }) {
  const fields = [
    ["edit-stage", "Stage", stages[details.stage]],
    ["edit-priority", "Priority", priorities[details.priority]],
    ["edit-printer", "Printer type", details.printer_type ?? "Any compatible printer"],
    ["edit-material", "Material", details.material ?? "No material preference"],
  ];
  return fields.map(([id, label, value]) => (
    <button key={id} type="button" id={id} className="design-fact" onClick={edit}>
      <span>{label}</span>
      {value}
    </button>
  ));
}

type ReferenceProps = { item: Design; query: ReturnType<typeof useReference> };

function Reference({ item, query }: ReferenceProps) {
  const url = item.details.source_url;
  return (
    <>
      <LinkedTarget item={item} query={query} />
      {url && (
        <p className="design-fact">
          <span>Saved address</span>
          {url}
        </p>
      )}
    </>
  );
}

function LinkedTarget({ item, query }: ReferenceProps) {
  if (!item.target) return <h2>{item.details.source_url ? "Saved link" : "Personal design"}</h2>;
  if ("unavailable" in item.target) return <Missing />;
  return <Resolved id={item.id} query={query} />;
}

function Missing() {
  return (
    <>
      <h2>Reference unavailable</h2>
      <p>This reference is no longer available. Your private notes are still here.</p>
    </>
  );
}

function Resolved({ id, query }: { id: string; query: ReferenceProps["query"] }) {
  if (query.isPending) return <p role="status">Checking reference…</p>;
  if (denied(query.error)) return <Missing />;
  if (query.isError) return <ReadFailure retry={() => void query.refetch()} />;
  return (
    <>
      <h2>{query.data.project.title}</h2>
      <Selection value={query.data} />
      <OpenProject value={query.data} id={id} />
    </>
  );
}

export function Linked({ item, show }: ItemProps) {
  const query = useReference(item.target);
  return (
    <>
      <PageHeader title="Linked to My Designs" />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">My Designs · Linked</p>
          <h2>{item.details.title}</h2>
          <p>Your notes, priority and progress are private. No files were copied.</p>
          <LinkedTarget item={item} query={query} />
          <Button onClick={() => show({ kind: "list" })}>My Designs</Button>
        </section>
        <section className="card project-panel">
          <p className="project-label">Good to know</p>
          <h2>Private reference</h2>
          <p>Other profiles don’t inherit your link. Access is checked again every time you resume.</p>
        </section>
      </div>
    </>
  );
}

const returnActions = {
  completed: { action: "reopen", label: "Reopen" },
  set_aside: { action: "resume", label: "Resume" },
} as const;

function Lifecycle({ item, show, write, verified }: ItemProps & { verified: boolean }) {
  const { id, status } = item;
  if (status === "active") {
    return (
      <>
        <Button variant="secondary" id="set_aside" onClick={() => show({ kind: "set_aside", id })}>
          Set aside
        </Button>
        <Button variant="secondary" id="complete" onClick={() => show({ kind: "complete", id })}>
          Complete
        </Button>
      </>
    );
  }
  if (item.target && !verified) return null;
  const { action, label } = returnActions[status];
  const resume = () => write.mutate({ action, id }, { onSuccess: () => show({ kind: "list" }) });
  return <Button onClick={resume}>{label}</Button>;
}
