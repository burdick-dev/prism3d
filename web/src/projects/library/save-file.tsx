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

function operation({ project, parent }: FileActionProps) {
  if (!parent) {
    return {
      action: "Add file",
      trigger: "Add file",
      style: "project-open",
      hint: "One file up to 64 MiB.",
      description: <>Add a CAD, STEP, STL, 3MF, G-code or supporting file to {project.title}.</>,
    };
  }
  const label = `${parent.revision.file_name}, revision ${parent.number}`;
  return {
    action: "Save revision",
    trigger: `Save revision from ${label}`,
    style: "project-chip",
    hint: "Keep the same extension. Up to 64 MiB.",
    description: (
      <>
        From <strong>{label}</strong>. All earlier revisions stay available.
      </>
    ),
  };
}

export function FileAction({ project, parent }: FileActionProps) {
  const [open, setOpen] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  if (!project.can_move) return null;
  const op = operation({ project, parent });

  function dismiss() {
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  return (
    <>
      <button
        ref={trigger}
        type="button"
        className={op.style}
        aria-haspopup="dialog"
        aria-label={op.trigger}
        onClick={() => setOpen(true)}
      >
        {op.action}
      </button>
      {open && <FileDialog project={project} parent={parent} op={op} dismiss={dismiss} />}
    </>
  );
}

type DialogProps = FileActionProps & { op: ReturnType<typeof operation>; dismiss: () => void };

type Selection = { attempt?: FileSave; problem?: string };

function selectionFor(file: File | undefined, id: string, parent?: FileRevision): Selection {
  if (!file) return {};
  const problem = revisionProblem(file, parent?.file_name);
  if (problem) return { problem };
  // Retrying the same selection replays the same save, even if only the response was lost.
  return { attempt: { id, save_id: newSaveId(), parent_revision_id: parent?.id, file } };
}

function useFileAttempt(project: Project, parent: FileActionProps["parent"], close: () => void) {
  const save = useSaveFile();
  const submitting = useRef(false);
  const [{ attempt, problem }, setSelection] = useState<Selection>({});

  function select(event: ChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0];
    save.reset();
    setSelection(selectionFor(file, project.id, parent?.revision));
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!attempt || submitting.current) return;
    submitting.current = true;
    save.mutate(attempt, {
      onSuccess: close,
      onError: () => {
        submitting.current = false;
      },
    });
  }

  return { save, problem, ready: !!attempt, select, submit, submitting };
}

function cancelDialog(event: React.SyntheticEvent<HTMLDialogElement>, busy: boolean, close: () => void) {
  if (event.target !== event.currentTarget) return;
  event.preventDefault();
  if (!busy) close();
}

function FileDialog({ project, parent, op, dismiss }: DialogProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const title = useId();
  useEffect(() => {
    const node = ref.current;
    node?.showModal();
    return () => node?.close();
  }, []);

  function close() {
    ref.current?.close();
    dismiss();
  }

  const { save, problem, ready, select, submit, submitting } = useFileAttempt(project, parent, close);
  const message = problem || save.error?.message;
  return (
    <dialog
      className="dialog save-file"
      ref={ref}
      aria-labelledby={title}
      closedby={save.isPending ? "none" : "closerequest"}
      onCancel={(event) => cancelDialog(event, submitting.current, close)}
    >
      <form className="dialog-body library-import" aria-labelledby={title} onSubmit={submit}>
        <h2 id={title}>{op.action}</h2>
        <p>{op.description}</p>
        <Field
          type="file"
          label="Project file"
          hint={op.hint}
          required
          disabled={save.isPending}
          aria-invalid={!!problem}
          onChange={select}
        />
        {message && <Banner>{message}</Banner>}
        <SaveActions save={save} project={project} action={op.action} ready={ready} close={close} />
      </form>
    </dialog>
  );
}

type SaveActionsProps = {
  save: ReturnType<typeof useSaveFile>;
  project: Project;
  action: string;
  ready: boolean;
  close: () => void;
};

function SaveActions({ save, project, action, ready, close }: SaveActionsProps) {
  return (
    <>
      {save.isPending && <p role="status">Saving to {project.location_name}…</p>}
      <div className="project-chips">
        <Button type="button" variant="secondary" onClick={close} disabled={save.isPending}>
          Cancel
        </Button>
        <Button type="submit" disabled={!ready || save.isPending}>
          {save.isError ? "Retry save" : action}
        </Button>
      </div>
    </>
  );
}
