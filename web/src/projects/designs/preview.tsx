import { type FormEvent, useRef } from "react";
import { Banner, Button, Field } from "../../ui";
import type { LibraryTarget } from "../data/designs";
import { newId } from "../data/id";
import { pendingCreation } from "../data/use-designs";
import { denied, useReference } from "../data/use-references";
import { readDesign } from "./form";
import type { PickProps } from "./picker";
import { ReadFailure, Selection } from "./selection";

type Props = PickProps & { target: LibraryTarget; reset: () => void };

function referenceHint(target: LibraryTarget) {
  if (target.snapshot_id) return "This snapshot keeps the files and revisions selected when it was saved.";
  if (target.revision_id) return "A later save won’t change this file revision.";
  if (target.model_id) return "This model opens with its current files.";
  return "This opens the project as it is now, not a frozen version.";
}

export function Preview(props: Props) {
  const query = useReference(props.target, true);
  if (query.isPending) return <p role="status">Checking reference…</p>;
  if (query.isError)
    return (
      <PreviewFailure error={query.error} retry={() => void query.refetch()} reset={props.reset} write={props.write} />
    );
  return (
    <div className="design-preview" hidden={query.isPlaceholderData}>
      <h2>{query.data.project.title}</h2>
      <Selection value={query.data} />
      <p>{referenceHint(props.target)}</p>
      {props.item ? <Replace {...props} item={props.item} /> : <Create {...props} />}
    </div>
  );
}

function PreviewFailure({
  error,
  retry,
  reset,
  write,
}: Pick<Props, "reset" | "write"> & { error: unknown; retry: () => void }) {
  return (
    <>
      {denied(error) ? <Banner>Reference unavailable</Banner> : <ReadFailure retry={retry} />}
      <Button variant="secondary" onClick={reset} disabled={!!pendingCreation(write)}>
        Change
      </Button>
    </>
  );
}

function Replace({ item, write, show, target, reset }: Props & Required<Pick<PickProps, "item">>) {
  function save() {
    write.mutate(
      { action: "link", id: item.id, target },
      { onSuccess: () => show({ kind: "detail", id: item.id }, "link-design") },
    );
  }
  return (
    <div className="project-chips">
      <Button onClick={save}>Save reference</Button>
      <Button variant="secondary" onClick={reset}>
        Change
      </Button>
    </div>
  );
}

function Create({ write, show, target, reset }: Props) {
  const pinned = pendingCreation(write);
  const sending = useRef(false);
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (sending.current) return;
    sending.current = true;
    const request = pinned ?? { requestId: newId(), details: readDesign(event.currentTarget), target };
    write.mutate(request, {
      onSuccess: (id) => show({ kind: "linked", id }),
      onError: () => {
        sending.current = false;
      },
    });
  }
  return (
    <form className="design-link-form" aria-label="New personal design" onSubmit={submit}>
      <Field
        name="title"
        label="Design title"
        required
        pattern=".*\S.*"
        maxLength={200}
        defaultValue={pinned?.details.title}
        disabled={!!pinned}
        hint="Give this experiment a private name."
      />
      <label>
        Private note
        <textarea
          name="notes"
          rows={3}
          maxLength={4000}
          disabled={!!pinned}
          defaultValue={pinned?.details.notes ?? ""}
        />
      </label>
      <div className="project-chips">
        <Button type="submit" disabled={write.isPending}>
          {pinned ? "Retry save" : "Add to My Designs"}
        </Button>
        <Button type="button" variant="secondary" disabled={!!pinned} onClick={reset}>
          Change
        </Button>
      </div>
    </form>
  );
}
