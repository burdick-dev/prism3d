import { type FormEvent, useRef, useState } from "react";
import { Banner, Button, Field, PageHeader, Select } from "../../ui";
import { type Design, type DesignDetails, DesignError, priorities, stages } from "../data/designs";
import { newId } from "../data/id";
import type { DesignWrite } from "../data/use-designs";
import type { Show } from "./navigation";

const modes = {
  idea: { title: "Start with an idea", heading: "Capture an idea", save: "Save idea" },
  link: { title: "Save a link", heading: "Keep a reference", save: "Save link" },
  edit: { title: "Edit personal details", heading: "Private details", save: "Save changes" },
};
type Mode = keyof typeof modes;
type Props = { mode: Mode; item?: Design; show: Show; write: DesignWrite };

function read(form: HTMLFormElement): DesignDetails {
  const fields = new FormData(form);
  const value = (key: string) => String(fields.get(key) ?? "").trim();
  const optional = (key: string) => value(key) || null;
  return {
    title: value("title"),
    notes: optional("notes"),
    source_url: optional("source_url"),
    stage: (value("stage") || "idea") as DesignDetails["stage"],
    priority: (value("priority") || "normal") as DesignDetails["priority"],
    printer_type: optional("printer_type"),
    material: optional("material"),
  };
}

function isCreation(request: DesignWrite["variables"]) {
  return request !== undefined && "requestId" in request;
}

function attempt(write: DesignWrite) {
  const { variables, error } = write;
  if (!isCreation(variables)) return;
  if (error instanceof DesignError && [413, 422].includes(error.status)) return;
  return variables;
}

function changes(original: DesignDetails, draft: DesignDetails): Partial<DesignDetails> {
  return Object.fromEntries(
    Object.entries(draft).filter(([key, value]) => original[key as keyof DesignDetails] !== value),
  );
}

function submission(item: Design | undefined, original: DesignDetails | undefined, form: HTMLFormElement) {
  const draft = read(form);
  if (item && original) return { action: "edit" as const, id: item.id, details: changes(original, draft) };
  return { requestId: newId(), details: draft };
}

function useDraft({ mode, item, show, write }: Props) {
  const sending = useRef(false);
  const pinned = attempt(write);
  const [details] = useState(item?.details);
  const [reviewed, review] = useState(details);
  const conflict = reviewed && item && Object.keys(changes(reviewed, item.details)).length > 0;
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (sending.current || conflict) return;
    sending.current = true;
    const change = pinned ?? submission(item, details, event.currentTarget);
    write.mutate(change, {
      onSuccess: (id) => show({ kind: "detail", id }),
      onError: () => {
        sending.current = false;
      },
    });
  }
  function cancel() {
    if (item) show({ kind: "detail", id: item.id }, "edit-design");
    else show({ kind: "choose" }, mode);
  }
  return { details, pinned, submit, cancel, conflict, keep: () => review(item?.details) };
}

export function DesignForm(props: Props) {
  const { mode, write } = props;
  const { title, heading, save } = modes[mode];
  const { details, pinned, submit, cancel, conflict, keep } = useDraft(props);
  return (
    <>
      <PageHeader title={title} />
      <div className="workspace-panels">
        <form aria-label={title} onSubmit={submit}>
          <h2>{heading}</h2>
          <Fields mode={mode} details={details} disabled={!!pinned} />
          {conflict && <Conflict keep={keep} pending={write.isPending} />}
          <div className="project-chips">
            <Button type="submit" disabled={write.isPending || conflict}>
              {pinned ? "Retry save" : save}
            </Button>
            <Button type="button" variant="secondary" onClick={cancel}>
              Cancel
            </Button>
          </div>
        </form>
        <Guidance mode={mode} />
      </div>
    </>
  );
}

function Fields({ mode, details, disabled }: { mode: Mode; details?: DesignDetails; disabled: boolean }) {
  return (
    <>
      <Field
        name="title"
        label="Title"
        maxLength={200}
        defaultValue={details?.title}
        required
        pattern=".*\S.*"
        disabled={disabled}
      />
      <Address mode={mode} value={details?.source_url} disabled={disabled} />
      <label>
        Private note
        <textarea name="notes" maxLength={4000} rows={4} defaultValue={details?.notes ?? ""} disabled={disabled} />
      </label>
      {details && <Preferences details={details} />}
    </>
  );
}

function Address({ mode, value, disabled }: { mode: Mode; value?: string | null; disabled: boolean }) {
  if (mode === "idea") return null;
  return (
    <Field
      name="source_url"
      type="url"
      label="Address"
      required={mode === "link"}
      defaultValue={value ?? ""}
      maxLength={4096}
      disabled={disabled}
    />
  );
}

function Conflict({ keep, pending }: { keep: () => void; pending: boolean }) {
  if (pending) return null;
  return (
    <>
      <Banner>
        This design changed in another tab. Keep your edits to replace only the fields you changed, or cancel to see the
        latest version.
      </Banner>
      <Button type="button" variant="secondary" onClick={keep}>
        Keep my edits
      </Button>
    </>
  );
}

const guidance = {
  idea: ["No project needed", "This idea belongs to you, not a shared Library project."],
  link: [
    "No download",
    "Saving stores the address only. It doesn’t contact the site, fetch a preview or import a design.",
  ],
  edit: [
    "Only your list changes",
    "Preferences don’t assign a printer or reserve material. Changing priority doesn’t move this design.",
  ],
};

function Guidance({ mode }: { mode: Mode }) {
  const [title, description] = guidance[mode];
  return (
    <section className="card project-panel">
      <p className="project-label">Good to know</p>
      <h2>{title}</h2>
      <p>{description}</p>
    </section>
  );
}

function Preferences({ details }: { details: DesignDetails }) {
  return (
    <>
      <Select name="stage" label="Stage" defaultValue={details.stage}>
        {Object.entries(stages).map(([value, text]) => (
          <option key={value} value={value}>
            {text}
          </option>
        ))}
      </Select>
      <Select name="priority" label="Priority" defaultValue={details.priority}>
        {Object.entries(priorities).map(([value, text]) => (
          <option key={value} value={value}>
            {text}
          </option>
        ))}
      </Select>
      <Field
        name="printer_type"
        label="Printer type"
        placeholder="Any compatible printer"
        defaultValue={details.printer_type ?? ""}
        maxLength={120}
      />
      <Field
        name="material"
        label="Material"
        placeholder="No material preference"
        defaultValue={details.material ?? ""}
        maxLength={120}
      />
    </>
  );
}
