import { type FormEvent, useState } from "react";
import { Banner, Button, Field } from "../../ui";
import type { Project } from "../data/library-api";
import { projectAddress } from "../location";
import { ProjectLink } from "../project-link";
import { type Detail, Rejection, type Summary } from "./api";
import { useCreate, useRelease, useRestore } from "./use-write";

const releaseNote = "A release is a permanent label. It does not publish anything.";
type Attempt = ReturnType<typeof useCreate> | ReturnType<typeof useRestore>;

function failureMessage(error: Error) {
  return error instanceof Rejection ? error.message : "Could not confirm the result. Retry this same request.";
}

function retrying(attempt: Attempt) {
  return attempt.pinned && attempt.error;
}

function Feedback({ attempt, reload }: { attempt: Attempt; reload: string }) {
  const { error, stale, pending } = attempt;
  if (pending) return <p role="status">Saving…</p>;
  if (!error) return null;
  return (
    <>
      <Banner code={error instanceof Rejection ? `rejected_${error.status}` : "unconfirmed"}>
        {failureMessage(error)}
      </Banner>
      {stale && (
        <Button
          type="button"
          variant="secondary"
          disabled={attempt.reload.isPending}
          onClick={() => attempt.reload.mutate()}
        >
          {reload}
        </Button>
      )}
    </>
  );
}

type CreateProps = { id: string; generation: number; snapshots: Summary[]; select: (id: string) => void };

function snapshotNameHint(name: string, snapshots: Summary[]) {
  const normalized = name.trim().toLowerCase();
  if (snapshots.some((item) => item.name.toLowerCase() === normalized)) {
    return "This name is already in use. Choose another.";
  }
  if (Array.from(name.trim()).length > 100) return "Shorten the name to 100 characters.";
  return undefined;
}

export function CreateSnapshot({ id, generation, snapshots, select }: CreateProps) {
  const attempt = useCreate(id);
  const {
    name: initial,
    description,
    release: marked,
  } = attempt.previous ?? { name: "", release: false, description: "" };
  const [name, setName] = useState(initial);
  const [notes, setNotes] = useState(description ?? "");
  const [release, setRelease] = useState(marked);
  // An uncertain request may already appear in a refreshed list. Keep its retry available.
  const invalidName = snapshotNameHint(name, attempt.pinned ? [] : snapshots);
  const longNotes = Array.from(notes.trim()).length > 2000;
  const disabled = [!name.trim(), invalidName, longNotes, attempt.pending, attempt.stale].some(Boolean);

  function submit(event: FormEvent) {
    event.preventDefault();
    if (disabled) return;
    const body = { generation, name: name.trim(), description: notes.trim() || null, release };
    attempt.submit(body, (result) => {
      setName("");
      setNotes("");
      setRelease(false);
      select(result.id);
    });
  }

  return (
    <form className="card snapshot-form" onSubmit={submit}>
      <p>Capture the latest saved revision of every file. Unsaved changes are not included or scanned.</p>
      <div className="library-optional">
        <Field
          label="Snapshot name"
          required
          hint={invalidName ?? "Up to 100 characters."}
          value={name}
          disabled={!!attempt.pinned}
          aria-invalid={!!invalidName}
          onChange={(event) => setName(event.currentTarget.value)}
        />
        <label>
          Snapshot notes
          <textarea
            value={notes}
            placeholder="Optional, up to 2,000 characters"
            aria-invalid={longNotes}
            disabled={!!attempt.pinned}
            onChange={(event) => setNotes(event.currentTarget.value)}
          />
        </label>
      </div>
      <label className="project-chips">
        <input
          type="checkbox"
          checked={release}
          disabled={!!attempt.pinned}
          onChange={(event) => setRelease(event.currentTarget.checked)}
        />
        Mark as release
      </label>
      <p className="library-file-meta">{releaseNote}</p>
      <Feedback attempt={attempt} reload="Reload files" />
      <Button type="submit" disabled={disabled}>
        {retrying(attempt) ? "Retry snapshot" : "Create snapshot"}
      </Button>
    </form>
  );
}

export function Release({ snapshot }: { snapshot: Detail }) {
  const release = useRelease(snapshot);
  return (
    <div className="project-chips">
      <Button type="button" variant="secondary" disabled={release.isPending} onClick={() => release.mutate()}>
        Mark as release
      </Button>
      <p className="library-file-meta">{releaseNote}</p>
      {release.isError && <Banner>Could not confirm the release label. Try again.</Banner>}
    </div>
  );
}

export function RestoreSnapshot({ project, snapshot }: { project: Project; snapshot: Detail }) {
  const attempt = useRestore(snapshot);
  const [open, setOpen] = useState(!!attempt.previous);
  const [title, setTitle] = useState(attempt.previous?.title ?? "");
  const tooLong = Array.from(title.trim()).length > 160;
  const disabled = [!title.trim(), tooLong, attempt.pending, attempt.stale].some(Boolean);

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!disabled) attempt.submit({ title: title.trim(), location_revision: project.location_revision });
  }

  function start() {
    attempt.clear();
    setTitle("");
    setOpen(true);
  }

  if (attempt.receipt)
    return (
      <div className="project-chips">
        <p role="status">
          Created {attempt.receipt.title}.{" "}
          <ProjectLink className="library-text-link" href={projectAddress(attempt.receipt.id)}>
            Open restored project
          </ProjectLink>
        </p>
        <Button type="button" variant="secondary" onClick={start}>
          Restore another copy
        </Button>
      </div>
    );
  if (!open)
    return (
      <Button type="button" variant="secondary" onClick={() => setOpen(true)}>
        Restore as new project
      </Button>
    );
  return (
    <form className="snapshot-form" onSubmit={submit}>
      <p>
        Restore {snapshot.name} and its dependencies into a new private project at{" "}
        <strong>{project.location_name}</strong>. This keeps edit history and never overwrites the source.
      </p>
      <Field
        label="New project title"
        hint="Up to 160 characters."
        required
        disabled={!!attempt.pinned}
        value={title}
        aria-invalid={tooLong}
        onChange={(event) => setTitle(event.currentTarget.value)}
      />
      <Feedback attempt={attempt} reload="Reload project" />
      <div className="project-chips">
        <Button type="submit" disabled={disabled}>
          {retrying(attempt) ? "Retry restore" : "Confirm restore"}
        </Button>
        <Button type="button" variant="secondary" disabled={!!attempt.pinned} onClick={() => setOpen(false)}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
