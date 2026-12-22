import { useId, useState } from "react";
import { ConfirmDialog } from "../../confirm-dialog";
import { useVisibleModal } from "../../dialog-visibility";
import { Button } from "../../ui";
import { type Calibration, maxReferences, type PlateAction, type Reference } from "./data";
import { Photo } from "./photo";

function ViewReference({
  reference,
  close,
  area,
}: {
  reference: Reference;
  close: () => void;
  area: Calibration["area"];
}) {
  const { dialog } = useVisibleModal();
  const id = useId();
  return (
    <dialog ref={dialog} className="dialog plate-reference" aria-labelledby={id} onCancel={close}>
      <div className="dialog-body">
        <h2 id={id}>{reference.name}</h2>
        <Photo area={area} image={reference.image} alt={`Empty reference: ${reference.name}`} />
        <Button onClick={close}>Close</Button>
      </div>
    </dialog>
  );
}

type Props = { data: Calibration; action: PlateAction; editing: boolean };

export function References({ data, action, editing }: Props) {
  const [view, setView] = useState<Reference>();
  const [removal, setRemoval] = useState<Reference>();
  return (
    <section className="card plate-references">
      <h2>
        Empty references ({data.references.length}/{maxReferences})
      </h2>
      {data.references.length === 0 && <p>No empty references yet.</p>}
      {data.references.map((ref) => (
        <div className="plate-row" key={ref.id}>
          <Button
            className="plate-thumb"
            aria-label={`View ${ref.name}`}
            disabled={action.busy}
            onClick={() => setView(ref)}
          >
            <img src={ref.image} alt="" />
            {ref.name}
            {!editing && <span>View</span>}
          </Button>
          {editing && (
            <Button
              variant="secondary"
              aria-label={`Remove ${ref.name}`}
              disabled={action.busy}
              onClick={() => setRemoval(ref)}
            >
              Remove
            </Button>
          )}
        </div>
      ))}
      {view && <ViewReference reference={view} area={data.area} close={() => setView(undefined)} />}
      {removal && (
        <ConfirmDialog
          title={`Remove ${removal.name}?`}
          confirm="Confirm removal"
          busyConfirm="Removing…"
          notice={null}
          onCancel={() => setRemoval(undefined)}
          onConfirm={() => {
            setRemoval(undefined);
            action.submit({ action: "remove", id: removal.id });
          }}
        >
          This empty reference will no longer be used for plate checks.
        </ConfirmDialog>
      )}
    </section>
  );
}
