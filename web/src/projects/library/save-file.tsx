import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { Banner, Button, Select } from "../../ui";
import { FileRejected, type FileRevision } from "../data/file-api";
import { listingProblem, missingSources, revisionProblem } from "../data/import-file";
import type { Project } from "../data/library-api";
import { newSaveId } from "../data/upload";
import { useSaveFile } from "../data/use-library";
import { DownloadFields } from "./download-fields";
import { useFileDialog } from "./file-dialogs";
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
      hint: "Choose one file.",
      description: () =>
        `Add a separate file to ${project.title}. To update a file, use Save revision on the earlier save.`,
    };
  }
  const label = `${parent.revision.file_name}, revision ${parent.number}`;
  return {
    action: "Save revision",
    trigger: `Save revision from ${label}`,
    style: "project-chip",
    hint: "Keep the same extension.",
    description: (current = label) => (
      <>
        From <strong>{current}</strong>. All earlier revisions stay available.
      </>
    ),
  };
}

export function FileAction({ project, parent }: FileActionProps) {
  const open = useFileDialog();
  if (!project.can_move) return null;
  const op = operation({ project, parent });

  function show() {
    open((dismiss) => <FileDialog project={project} parent={parent} op={op} dismiss={dismiss} />, parent?.revision.id);
  }

  return (
    <button type="button" className={op.style} aria-haspopup="dialog" aria-label={op.trigger} onClick={show}>
      {op.action}
    </button>
  );
}

type DialogProps = FileActionProps & { op: ReturnType<typeof operation>; dismiss: () => void };

function retryPolicy(save: ReturnType<typeof useSaveFile>) {
  // Only a definite validation rejection lets edits discard a save ID.
  const rejected = save.error instanceof FileRejected;
  return {
    locked: !!save.variables && !rejected,
    reset: rejected ? save.reset : undefined,
  };
}

function useFileAttempt({ project, parent }: FileActionProps) {
  const save = useSaveFile();
  const picker = useInputPicker(project, parent?.revision.id);
  const [model, setModel] = useState("");
  const [file, setFile] = useState<File>();
  const [listing, setListing] = useState("");
  const source_url = listing.trim();
  const sources = parent ? [parent.revision.id, ...picker.ids] : picker.ids;
  const fileError =
    (file && revisionProblem(file, parent?.revision.file_name)) ??
    (missingSources(picker.history, sources) ? "Reload the project to check the selected revisions." : undefined);

  function upload(selected: File) {
    // A lost response may hide a successful save. Replay the entire request unchanged.
    return save.mutateAsync(
      save.variables ?? {
        id: project.id,
        save_id: newSaveId(),
        file: selected,
        source_url,
        parent_revision_id: parent?.revision.id,
        model_id: model,
        derivation: picker.derivation,
      },
    );
  }

  return {
    save,
    picker,
    model,
    setModel,
    fields: { file, setFile, listing, setListing, fileError, urlError: listingProblem(source_url) },
    ...retryPolicy(save),
    upload: file && (() => upload(file)),
  };
}

function fileSubmission({ fields, picker, save, upload, reset }: ReturnType<typeof useFileAttempt>) {
  const problem = [fields.fileError, fields.urlError, picker.problem].find(Boolean);
  return { submit: problem ? undefined : upload, reset, message: problem || save.error?.message };
}

function FileDialog({ project, parent, op, dismiss }: DialogProps) {
  const attempt = useFileAttempt({ project, parent });
  const { save, picker, locked } = attempt;
  return (
    <FileForm
      title={op.action}
      action={save.isError ? "Retry save" : op.action}
      status={save.isPending ? `Saving to ${project.location_name}…` : undefined}
      {...fileSubmission(attempt)}
      dismiss={dismiss}
    >
      <p>{op.description(picker.current?.label)}</p>
      <DownloadFields
        {...attempt.fields}
        history={picker.history}
        parent={parent?.revision}
        hint={op.hint}
        disabled={locked}
      />
      {!parent && <ModelPicker attempt={attempt} />}
      <InputPicker picker={picker} disabled={locked} />
    </FileForm>
  );
}

function ModelPicker({ attempt }: { attempt: ReturnType<typeof useFileAttempt> }) {
  const models = attempt.picker.models;
  if (!models?.length) return null;
  return (
    <Select
      label="Model"
      value={attempt.model}
      disabled={attempt.locked}
      onChange={(e) => attempt.setModel(e.currentTarget.value)}
    >
      <option value="">Project files</option>
      {models.map(({ id, name }) => (
        <option key={id} value={id}>
          {name}
        </option>
      ))}
    </Select>
  );
}

type FormProps = {
  title: string;
  action?: string;
  status?: string;
  message?: string;
  submit?: () => Promise<unknown>;
  reset?: () => void;
  dismiss: () => void;
  children: React.ReactNode;
};

function useModalForm({ submit, dismiss }: FormProps) {
  const ref = useRef<HTMLDialogElement>(null);
  const submitting = useRef(false);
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

  return { ref, confirm, close, submitting };
}

export function FileForm(props: FormProps) {
  const { title, status, reset, children } = props;
  const titleId = useId();
  const { ref, confirm, close, submitting } = useModalForm(props);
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
        <FormFeedback message={props.message} status={status} />
        <FormActions {...props} dismiss={close} />
      </form>
    </dialog>
  );
}

function FormFeedback({ message, status }: Pick<FormProps, "message" | "status">) {
  return (
    <>
      {message && <Banner>{message}</Banner>}
      {status && <p role="status">{status}</p>}
    </>
  );
}

function FormActions({ status, action, submit, dismiss }: FormProps) {
  return (
    <div className="project-chips">
      <Button type="button" variant="secondary" onClick={dismiss} disabled={!!status}>
        {action ? "Cancel" : "Close"}
      </Button>
      {action && (
        <Button type="submit" disabled={!submit || !!status}>
          {action}
        </Button>
      )}
    </div>
  );
}
