import { useState } from "react";
import type { FileRevision, ProjectFile } from "../data/file-api";
import type { Project } from "../data/library-api";
import { useRecordInputs } from "../data/use-library";
import { InputPicker, useInputPicker } from "./input-picker";
import { FileForm } from "./save-file";

type Target = { project: Project; file: ProjectFile; revision: FileRevision; number: number };

export function RecordInputs(target: Target) {
  const [open, setOpen] = useState(false);
  const { project, revision, number } = target;
  if (!project.can_move || revision.derivation !== null) return null;
  const label = `${revision.file_name}, revision ${number}`;
  return (
    <>
      <button
        type="button"
        className="project-chip"
        aria-haspopup="dialog"
        aria-label={`Record inputs for ${label}`}
        onClick={() => setOpen(true)}
      >
        Record inputs
      </button>
      {open && <RecordDialog {...target} label={label} dismiss={() => setOpen(false)} />}
    </>
  );
}

type DialogProps = Target & { label: string; dismiss: () => void };

function RecordDialog({ project, file, revision, label, dismiss }: DialogProps) {
  const record = useRecordInputs();
  const picker = useInputPicker(project, revision.id);
  const model = picker.models?.find(({ id }) => id === file.model_id);
  const { derivation, problem } = picker;

  const request = derivation && !problem ? { id: project.id, revisionId: revision.id, derivation } : undefined;

  return (
    <FileForm
      title="Record inputs"
      action="Record inputs"
      status={record.isPending ? "Recording inputs…" : undefined}
      message={problem || record.error?.message}
      submit={request && (() => record.mutateAsync(request))}
      reset={record.isError ? record.reset : undefined}
      dismiss={dismiss}
    >
      <p>
        Confirm the inputs for{" "}
        <strong>
          {model?.name ?? "Project files"} · {label}
        </strong>
        . Inputs cannot be changed once recorded. The file and its revision history stay intact.
      </p>
      <InputPicker picker={picker} disabled={record.isPending} required />
    </FileForm>
  );
}
