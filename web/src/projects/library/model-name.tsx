import { useState } from "react";
import { Button, Field } from "../../ui";
import type { ProjectModel } from "../data/file-api";
import { useNameModel } from "../data/models";
import { FileForm } from "./save-file";

type Props = { projectId: string; model?: ProjectModel | undefined };

function operation(model?: ProjectModel) {
  if (model) return { title: "Rename model", action: "Save name", initial: model.name };
  return { title: "New model", action: "Create model", initial: "" };
}

export function ModelName({ projectId, model }: Props) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        type="button"
        className="project-chip"
        aria-haspopup="dialog"
        aria-label={model ? `Rename ${model.name}` : undefined}
        onClick={() => setOpen(true)}
      >
        {model ? "Rename" : "New model"}
      </Button>
      {open && <NameDialog projectId={projectId} model={model} dismiss={() => setOpen(false)} />}
    </>
  );
}

function NameDialog({ projectId, model, dismiss }: Props & { dismiss: () => void }) {
  const { title, action, initial } = operation(model);
  const [draft, setDraft] = useState(initial);
  const save = useNameModel(projectId, model?.id);
  const name = draft.trim();
  const tooLong = Array.from(name).length > 80;

  async function submit() {
    await save.mutateAsync(name);
  }

  return (
    <FileForm
      title={title}
      action={action}
      status={save.isPending ? "Saving model…" : undefined}
      message={save.error?.message}
      code={save.error ? "save_failed" : undefined}
      submit={name && !tooLong ? submit : undefined}
      reset={save.reset}
      dismiss={dismiss}
    >
      <Field
        label="Model name"
        hint="Choose a unique name in this project, up to 80 characters."
        required
        value={draft}
        disabled={save.isPending}
        aria-invalid={tooLong}
        onChange={(event) => setDraft(event.currentTarget.value)}
      />
    </FileForm>
  );
}
