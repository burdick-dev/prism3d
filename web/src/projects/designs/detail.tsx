import { Button, PageHeader } from "../../ui";
import { type Design, priorities, stages } from "../data/designs";
import { reference, statuses, unavailable } from "./list";
import type { ItemProps } from "./page";

export function Detail(props: ItemProps) {
  const { item, show } = props;
  const { id, details, target } = item;
  const edit = () => show({ kind: "edit", id });
  return (
    <>
      <PageHeader title={details.title} />
      <div className="workspace-panels">
        <section className="card project-panel">
          <p className="project-label">My Designs · {statuses[item.status]}</p>
          <Reference item={item} />
          <div className="design-fact design-note">
            <span>Your note</span>
            {details.notes ?? "No note yet"}
          </div>
          <div className="project-chips">
            <Button id="edit-design" onClick={edit}>
              Edit details
            </Button>
            {unavailable(target) && (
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
            <Lifecycle {...props} />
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

function Reference({ item }: { item: Design }) {
  const url = item.details.source_url;
  const label = reference(item.target) ?? personalLabel(url);
  return (
    <>
      <h2>{label}</h2>
      {unavailable(item.target) && <p>This reference is no longer available. Your private notes are still here.</p>}
      {url && (
        <p className="design-fact">
          <span>Saved address</span>
          {url}
        </p>
      )}
    </>
  );
}

function personalLabel(url: string | null) {
  return url ? "Saved link" : "Personal design";
}

const returnActions = {
  completed: { action: "reopen", label: "Reopen" },
  set_aside: { action: "resume", label: "Resume" },
} as const;

function Lifecycle({ item, show, write }: ItemProps) {
  const { id, status, target } = item;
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
  if (unavailable(target)) return null;
  const { action, label } = returnActions[status];
  const resume = () => write.mutate({ action, id }, { onSuccess: () => show({ kind: "list" }) });
  return <Button onClick={resume}>{label}</Button>;
}
