import type { Derivation, FileRevision } from "../data/file-api";
import type { Project } from "../data/library-api";
import { useRecordInputs } from "../data/use-library";
import { useFileDialog } from "./file-dialogs";
import { InputPicker, useInputPicker } from "./input-picker";
import { FileForm } from "./save-file";

type Target = { project: Project; revision: FileRevision; number: number };

export function RecordInputs(target: Target) {
  const open = useFileDialog();
  const { project, revision, number } = target;
  if (!project.can_move || revision.derivation !== null) return null;
  const label = `${revision.file_name}, revision ${number}`;
  return (
    <button
      type="button"
      className="project-chip"
      aria-haspopup="dialog"
      aria-label={`Record inputs for ${label}`}
      onClick={() => open((dismiss) => <RecordDialog {...target} label={label} dismiss={dismiss} />, revision.id)}
    >
      Record inputs
    </button>
  );
}

type DialogProps = Target & { label: string; dismiss: () => void };

function RecordDialog({ project, revision, label, dismiss }: DialogProps) {
  const record = useRecordInputs();
  const picker = useInputPicker(project, revision.id);
  const recorded = picker.current?.derivation;
  const title = picker.current?.label ?? label;
  if (recorded && !record.isPending) {
    return (
      <FileForm
        title="Record inputs"
        dismiss={dismiss}
        message="Inputs already recorded. These are the saved inputs."
        code="already_recorded"
      >
        <p>{title}</p>
        <SavedInputs inputs={recorded} choices={picker.choices} />
      </FileForm>
    );
  }
  const submission = inputSubmission(record, picker, project.id, revision.id);

  return (
    <FileForm title="Record inputs" action="Record inputs" {...submission} dismiss={dismiss}>
      <p>
        Confirm the inputs for <strong>{title}</strong>. Inputs cannot be changed once recorded. The file and its
        revision history stay intact.
      </p>
      <InputPicker picker={picker} disabled={record.isPending} required />
    </FileForm>
  );
}

function inputSubmission(
  record: ReturnType<typeof useRecordInputs>,
  { derivation, problem }: ReturnType<typeof useInputPicker>,
  id: string,
  revisionId: string,
) {
  const submit = derivation && (() => record.mutateAsync({ id, revisionId, derivation }));
  return {
    submit,
    status: record.isPending ? "Recording inputs…" : undefined,
    message: problem?.message || record.error?.message,
    code: problem?.code ?? (record.error ? "record_failed" : undefined),
    reset: record.reset,
  };
}

function SavedInputs({ inputs, choices }: { inputs: Derivation; choices: { id: string; label: string }[] }) {
  const labels = new Map(choices.map(({ id, label }) => [id, label]));
  return (
    <>
      <ul>
        {inputs.revision_ids.map((id) => (
          <li key={id}>{labels.get(id) ?? id}</li>
        ))}
      </ul>
      {inputs.tool && <p>{inputs.tool}</p>}
      {inputs.settings && <p>{inputs.settings}</p>}
    </>
  );
}
