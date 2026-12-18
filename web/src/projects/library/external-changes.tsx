import { useId, useState } from "react";
import { Banner, Button, Select } from "../../ui";
import { type ExternalChange, externalError, type Review } from "../data/external-api";
import type { ProjectModel } from "../data/file-api";
import type { Project } from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { useExternalChanges } from "../data/use-external-changes";
import { useProjectFiles } from "../data/use-library";
import "./external-changes.css";

type Changes = ReturnType<typeof useExternalChanges>;
type ReviewProps = { save: (review: Review) => void; disabled: boolean; models?: ProjectModel[] };
type ItemProps = ReviewProps & { change: ExternalChange };

export function ExternalChanges({ project }: { project: Project }) {
  const title = useId();
  const changes = useExternalChanges(project);
  const { scan, apply, rescan, recovering } = changes;
  const history = useProjectFiles(project, { refetchOnMount: false });
  if (scan.data === null) return null;
  return (
    <section className="external-changes" aria-labelledby={title}>
      <header className="project-result-heading">
        <h3 id={title} className="library-subtitle">
          External changes
        </h3>
        <Button
          type="button"
          variant="secondary"
          disabled={scan.isFetching || apply.isPending || recovering}
          onClick={rescan}
        >
          Scan again
        </Button>
      </header>
      {scan.data?.capture && (
        <p className="library-file-meta">
          {scan.isError || apply.isError
            ? "Automatic capture is paused. Choose Scan again to resume."
            : "Automatic capture is on for selected file kinds. Projects checks every minute while this page is visible."}
        </p>
      )}
      <ReviewList {...changes} models={history.data?.models} />
    </section>
  );
}

function ReviewList({ scan, apply, save, models, recovering }: Changes & { models?: ProjectModel[] }) {
  if (recovering) return <p role="status">Checking project history and publication…</p>;
  if (apply.error) return <Banner>{externalError(apply.error, "Could not confirm the save. Scan again.")}</Banner>;
  if (scan.isFetching && !scan.data?.capture) return <p role="status">Scanning working copies…</p>;
  if (scan.error)
    return <Banner>{externalError(scan.error, "Could not check for external changes. Scan again.")}</Banner>;
  return (
    <>
      <p role="status" className="library-file-meta">
        {scan.isFetching ? "Scanning working copies…" : reviewStatus(scan.data?.changes, apply.isPending)}
      </p>
      {scan.data?.changes.map((change) => (
        <ChangeRow
          key={
            change.kind === "new" && scan.data?.capture
              ? JSON.stringify(change)
              : `${scan.dataUpdatedAt}:${change.path}`
          }
          change={change}
          disabled={apply.isPending || scan.isFetching}
          models={models}
          save={save}
        />
      ))}
    </>
  );
}

function reviewStatus(changes: ExternalChange[] | undefined, applying: boolean) {
  if (applying) return "Applying change…";
  if (!changes?.length) return "No external changes.";
  return "Review the changes below before saving them manually.";
}

const actions = {
  modified: "Save revision",
  new: "Add file",
  renamed: "Confirm move",
  missing: "Restore copy",
  conflict: "Save branch",
};

function changeDescription({ kind, previous_path, revision_number }: ExternalChange) {
  const revision = `revision ${revision_number}`;
  const descriptions = {
    modified: `Modified since ${revision}. Save as a new revision.`,
    new: "New file. Adding it will not run it or assign inputs.",
    renamed: `Moved from ${previous_path}. Keep the same file and ${revision}.`,
    missing: `Missing copy. Nothing was deleted from history. Restore ${revision} only if the path is still empty.`,
    conflict: `Conflict: this edit started from older ${revision}. Saving a branch keeps the newer revision.`,
    pending: "Pending: the file may be busy, too new or too large. Scan again later.",
  };
  return descriptions[kind];
}

function ChangeRow(props: ItemProps) {
  const { change } = props;
  const { kind, path, size } = change;
  return (
    <fieldset className="external-change" aria-label={path}>
      <div className="project-result-heading">
        <strong>{path}</strong>
        <span className="library-file-meta">{projectSize(size)}</span>
      </div>
      <p>{changeDescription(change)}</p>
      {kind === "new" ? <NewFile {...props} /> : <ExistingFile {...props} />}
    </fieldset>
  );
}

function ExistingFile({ change, disabled, save }: ItemProps) {
  const conflict = change.kind === "conflict";
  const [confirmed, setConfirmed] = useState(!conflict);
  if (change.kind === "pending") return null;
  return (
    <>
      {conflict && (
        <label className="project-chips">
          <input
            type="checkbox"
            checked={confirmed}
            disabled={disabled}
            onChange={(event) => setConfirmed(event.currentTarget.checked)}
          />
          Keep the newer revision and save a branch
        </label>
      )}
      <Button type="button" disabled={disabled || !confirmed} onClick={() => save({ change })}>
        {actions[change.kind]}
      </Button>
    </>
  );
}

function useModelSelection(change: ExternalChange, models: ProjectModel[]) {
  const [model, setModel] = useState(() => change.model_id ?? "");
  const unavailable = model !== "" && !models.some(({ id }) => id === model);
  return { model, setModel, unavailable };
}

function NewFile({ change, models = [], disabled, save }: ItemProps) {
  const { model, setModel, unavailable } = useModelSelection(change, models);
  return (
    <div className="file-model">
      <Select label="Model" value={model} disabled={disabled} onChange={(event) => setModel(event.currentTarget.value)}>
        <option value="">Unassigned</option>
        {unavailable && (
          <option value={model} disabled>
            Suggested model unavailable
          </option>
        )}
        {models.map(({ id, name }) => (
          <option key={id} value={id}>
            {name}
          </option>
        ))}
      </Select>
      <Button
        type="button"
        disabled={disabled || unavailable}
        onClick={() => save({ change, model_id: model || null })}
      >
        {actions.new}
      </Button>
    </div>
  );
}
