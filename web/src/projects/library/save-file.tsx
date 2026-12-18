import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { Banner, Button, Field, Select } from "../../ui";
import { FileRejected, type FileRevision } from "../data/file-api";
import { revisionProblem } from "../data/import-file";
import type { Project } from "../data/library-api";
import { newSaveId } from "../data/upload";
import { useSaveFile } from "../data/use-library";
import { InputPicker, useInputPicker } from "./input-picker";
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

function FileDialog({ project, parent, op, dismiss }: DialogProps) {
  const save = useSaveFile();
  const picker = useInputPicker(project, parent?.revision.id);
  const [model, setModel] = useState("");
  const [file, setFile] = useState<File>();
  const problem = file && revisionProblem(file, parent?.revision.file_name);
  const locked = !!save.variables && !(save.error instanceof FileRejected);

  function upload(selected: File) {
    // A lost response may hide a successful save. Replay the entire request unchanged.
    return save.mutateAsync(
      save.variables ?? {
        id: project.id,
        save_id: newSaveId(),
        file: selected,
        parent_revision_id: parent?.revision.id,
        model_id: model,
        derivation: picker.derivation,
      },
    );
  }

  return (
    <FileForm
      title={op.action}
      action={save.isError ? "Retry save" : op.action}
      status={save.isPending ? `Saving to ${project.location_name}…` : undefined}
      message={problem || picker.problem || save.error?.message}
      submit={file && !problem && !picker.problem ? () => upload(file) : undefined}
      reset={save.isError ? save.reset : undefined}
      dismiss={dismiss}
    >
      <p>{op.description}</p>
      <Field
        type="file"
        label="Project file"
        hint={op.hint}
        required
        disabled={save.isPending}
        aria-invalid={!!problem}
        onChange={(event) => setFile(event.currentTarget.files?.[0])}
      />
      {!parent && !!picker.models?.length && (
        <Select label="Model" value={model} disabled={locked} onChange={(e) => setModel(e.currentTarget.value)}>
          <option value="">Project files</option>
          {picker.models.map(({ id, name }) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </Select>
      )}
      <InputPicker picker={picker} disabled={locked} />
    </FileForm>
  );
}

type FormProps = {
  title: string;
  action: string;
  status?: string;
  message?: string;
  submit?: () => Promise<unknown>;
  reset?: () => void;
  dismiss: () => void;
  children: React.ReactNode;
};

export function FileForm({ title, action, status, message, submit, reset, dismiss, children }: FormProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const submitting = useRef(false);
  const titleId = useId();
  useEffect(() => {
    const node = ref.current;
    node?.showModal();
    return () => node?.close();
  }, []);

  function close() {
    ref.current?.close();
    dismiss();
  }

  async function confirm(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!submit || submitting.current) return;
    submitting.current = true;
    try {
      await submit();
    } catch {
      // The mutation supplies the error banner; leave the form open for correction or retry.
      submitting.current = false;
      return;
    }
    close();
  }

  return (
    <dialog
      className="dialog save-file"
      ref={ref}
      aria-labelledby={titleId}
      closedby={status ? "none" : "closerequest"}
      onCancel={(event) => {
        if (event.target !== event.currentTarget) return;
        event.preventDefault();
        if (!submitting.current) close();
      }}
    >
      <form className="dialog-body library-import" aria-labelledby={titleId} onSubmit={confirm} onChange={reset}>
        <h2 id={titleId}>{title}</h2>
        {children}
        {message && <Banner>{message}</Banner>}
        {status && <p role="status">{status}</p>}
        <div className="project-chips">
          <Button type="button" variant="secondary" onClick={close} disabled={!!status}>
            Cancel
          </Button>
          <Button type="submit" disabled={!submit || !!status}>
            {action}
          </Button>
        </div>
      </form>
    </dialog>
  );
}
