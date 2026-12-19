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
  return {
    title: value("title"),
    notes: value("notes") || null,
    source_url: value("source_url") || null,
    stage: (value("stage") || "idea") as DesignDetails["stage"],
    priority: (value("priority") || "normal") as DesignDetails["priority"],
    printer_type: value("printer_type") || null,
    material: value("material") || null,
  };
}

function attempt(write: DesignWrite) {
  const { variables, error } = write;
  if (!variables || !("requestId" in variables)) return;
  if (error instanceof DesignError && [413, 422].includes(error.status)) return;
  return variables;
}

function changes(original: DesignDetails, draft: DesignDetails): Partial<DesignDetails> {
  return Object.fromEntries(
    Object.entries(draft).filter(([key, value]) => original[key as keyof DesignDetails] !== value),
  );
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
    const draft = pinned?.details ?? read(event.currentTarget);
    const change =
      item && details
        ? { action: "edit" as const, id: item.id, details: changes(details, draft) }
        : (pinned ?? { requestId: newId(), details: draft });
    write.mutate(change, {
      onSuccess: (id) => show({ kind: "detail", id }, item ? "edit-design" : undefined),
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
  const { mode, item, write } = props;
  const { title, heading, save } = modes[mode];
  const { details, pinned, submit, cancel, conflict, keep } = useDraft(props);
  return (
    <>
      <PageHeader title={title} />
      <div className="workspace-panels">
        <form aria-label={title} onSubmit={submit}>
          <h2>{heading}</h2>
          <Field
            name="title"
            label="Title"
            maxLength={200}
            defaultValue={details?.title}
            required
            pattern=".*\S.*"
            disabled={!!pinned}
          />
          {mode !== "idea" && (
            <Field
              name="source_url"
              type="url"
              label="Address"
              required={mode === "link"}
              defaultValue={details?.source_url ?? ""}
              maxLength={4096}
              disabled={!!pinned}
            />
          )}
          <label>
            Private note
            <textarea name="notes" maxLength={4000} rows={4} defaultValue={details?.notes ?? ""} disabled={!!pinned} />
          </label>
          {details && <Preferences details={details} />}
          {conflict && !write.isPending && (
            <>
              <Banner>
                This design changed in another tab. Keep your edits to replace only the fields you changed, or cancel to
                see the latest version.
              </Banner>
              <Button type="button" variant="secondary" onClick={keep}>
                Keep my edits
              </Button>
            </>
          )}
          <div className="project-chips">
            <Button type="submit" disabled={write.isPending || conflict}>
              {pinned ? "Retry save" : save}
            </Button>
            <Button type="button" variant="secondary" onClick={cancel}>
              Cancel
            </Button>
          </div>
        </form>
        <section className="card project-panel">
          <p className="project-label">Good to know</p>
          {mode === "link" ? (
            <>
              <h2>No download</h2>
              <p>Saving stores the address only. It doesn’t contact the site, fetch a preview or import a design.</p>
            </>
          ) : (
            <>
              <h2>{item ? "Only your list changes" : "No project needed"}</h2>
              <p>
                {item
                  ? "Preferences don’t assign a printer or reserve material. Changing priority doesn’t move this design."
                  : "This idea belongs to you, not a shared Library project."}
              </p>
            </>
          )}
        </section>
      </div>
    </>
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
