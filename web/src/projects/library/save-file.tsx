import { type ChangeEvent, type FormEvent, useEffect, useId, useRef, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import type { FileRevision, FileSave } from "../data/file-api";
import { revisionProblem } from "../data/import-file";
import type { Project } from "../data/library-api";
import { newSaveId } from "../data/upload";
import { useSaveFile } from "../data/use-library";
import "../../confirm-dialog.css";
import "./save-file.css";

type FileActionProps = {
  project: Project;
  parent?: { revision: FileRevision; number: number };
};

export function FileAction({ project, parent }: FileActionProps) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  if (!project.can_move) return null;
  const label = parent ? `${parent.revision.file_name}, revision ${parent.number}` : undefined;
  const action = parent ? "Save revision" : "Add file";

  function dismiss() {
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        className={parent ? "project-chip" : "project-open"}
        aria-haspopup="dialog"
        aria-label={label ? `Save revision from ${label}` : undefined}
        onClick={() => setOpen(true)}
      >
        {action}
      </button>
      {open && <FileDialog project={project} parent={parent} label={label} action={action} dismiss={dismiss} />}
    </>
  );
}

type DialogProps = FileActionProps & { label?: string; action: string; dismiss: () => void };

function FileDialog({ project, parent, label, action, dismiss }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const title = useId();
  const save = useSaveFile();
  const submitting = useRef(false);
  const [attempt, setAttempt] = useState<FileSave>();
  const problem = attempt && revisionProblem(attempt.file, parent?.revision.file_name);
  useEffect(() => {
    const node = ref.current;
    node?.showModal();
    return () => node?.close();
  }, []);

  function close() {
    ref.current?.close();
    dismiss();
  }

  function select(event: ChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0];
    save.reset();
    // Retrying the same selection replays the same save, even if only the response was lost.
    setAttempt(file && { id: project.id, save_id: newSaveId(), parent_revision_id: parent?.revision.id, file });
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!attempt || problem || submitting.current) return;
    submitting.current = true;
    save.mutate(attempt, {
      onSuccess: close,
      onError: () => {
        submitting.current = false;
      },
    });
  }

  return (
    <dialog
      className="dialog save-file"
      ref={ref}
      aria-labelledby={title}
      closedby={save.isPending ? "none" : "closerequest"}
      onCancel={(event) => {
        if (event.target !== event.currentTarget) return;
        event.preventDefault();
        if (!submitting.current) close();
      }}
    >
      <form className="dialog-body library-import" aria-labelledby={title} onSubmit={submit}>
        <h2 id={title}>{action}</h2>
        {label ? (
          <p>
            From <strong>{label}</strong>. All earlier revisions stay available.
          </p>
        ) : (
          <p>Add a CAD, STEP, STL, 3MF, G-code or supporting file to {project.title}.</p>
        )}
        <Field
          type="file"
          label="Project file"
          hint={parent ? "Keep the same extension. Up to 64 MiB." : "One file up to 64 MiB."}
          required
          disabled={save.isPending}
          aria-invalid={!!problem}
          onChange={select}
        />
        {problem || save.isError ? <Banner>{problem || save.error?.message}</Banner> : null}
        {save.isPending && <p role="status">Saving to {project.location_name}…</p>}
        <div className="project-chips">
          <Button type="button" variant="secondary" onClick={close} disabled={save.isPending}>
            Cancel
          </Button>
          <Button type="submit" disabled={!attempt || !!problem || save.isPending}>
            {save.isError ? "Retry save" : action}
          </Button>
        </div>
      </form>
    </dialog>
  );
}
