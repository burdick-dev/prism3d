import { useEffect, useId, useRef, useState } from "react";
import { Banner, Button } from "../../ui";
import type { ProjectHistory } from "../data/file-api";
import type { Project } from "../data/library-api";
import { projectSource } from "../data/project-presentation";
import { useDestination } from "../data/use-destination";
import { useMoveProject } from "../data/use-library";
import { Destination } from "./destination";
import { ProjectCover } from "./project-cover";
import "../../confirm-dialog.css";
import "./move-project.css";

export function MoveProject({ project, history }: { project: Project; history?: ProjectHistory }) {
  const [open, setOpen] = useState(false);
  if (history?.files.some((file) => file.revisions.some((revision) => revision.permissions))) {
    return <p>Reviewed files need permission for a new storage location.</p>;
  }
  return (
    <>
      <Button type="button" variant="secondary" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        Move project
      </Button>
      {open ? <MoveDialog project={project} dismiss={() => setOpen(false)} /> : null}
    </>
  );
}

function MoveDialog({ project, dismiss }: { project: Project; dismiss: () => void }) {
  const ref = useRef<HTMLDialogElement>(null);
  const title = useId();
  const choice = useDestination({ sourceId: project.location_id });
  const move = useMoveProject();
  const destination = move.isPending ? undefined : choice.destination;
  useEffect(() => {
    const node = ref.current;
    node?.showModal();
    return () => node?.close();
  }, []);

  function confirm() {
    if (!destination) return;
    move.mutate(
      {
        id: project.id,
        source_id: project.location_id,
        location_id: destination.id,
        location_revision: project.location_revision,
      },
      { onSuccess: dismiss },
    );
  }

  return (
    <dialog
      className="dialog move-project"
      ref={ref}
      aria-labelledby={title}
      closedby={move.isPending ? "none" : "closerequest"}
      onCancel={(event) => {
        event.preventDefault();
        if (!move.isPending) dismiss();
      }}
    >
      <div className="dialog-body">
        <h2 id={title}>Move project?</h2>
        <div className="move-summary">
          <ProjectCover project={project} thumbnail />
          <div>
            <strong>{project.title}</strong>
            <p>
              {projectSource(project.source_url).name} · {project.file_name}
            </p>
          </div>
        </div>
        <div className="project-destination">
          From <strong>{project.location_name}</strong>
        </div>
        <Destination choice={choice} label="To" disabled={move.isPending} />
        <p>All revisions move together. The original stays available until every file is verified.</p>
        <MoveActions move={move} disabled={!destination} confirm={confirm} dismiss={dismiss} />
      </div>
    </dialog>
  );
}

function MoveActions({
  move,
  disabled,
  confirm,
  dismiss,
}: {
  move: ReturnType<typeof useMoveProject>;
  disabled: boolean;
  confirm: () => void;
  dismiss: () => void;
}) {
  return (
    <>
      {move.isError ? <Banner>{move.error.message}</Banner> : null}
      <div className="project-chips">
        <Button type="button" disabled={disabled} onClick={confirm}>
          {move.isPending ? "Moving…" : move.isError ? "Retry move" : "Move project"}
        </Button>
        <Button type="button" variant="secondary" disabled={move.isPending} onClick={dismiss}>
          Cancel
        </Button>
      </div>
    </>
  );
}
