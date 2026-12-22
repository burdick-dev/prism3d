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
type ReviewProps = { save: (review: Review) => void; disabled: boolean; models?: ProjectModel[] | undefined };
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
      <CaptureStatus scan={scan} apply={apply} />
      <ReviewList {...changes} models={history.data?.models} />
    </section>
  );
}

function CaptureStatus({ scan, apply }: Pick<Changes, "scan" | "apply">) {
  if (!scan.data?.capture) return null;
  const paused = scan.isError || apply.isError;
  return (
    <p className="library-file-meta">
      {paused
        ? "Automatic capture is paused. Choose Scan again to resume."
        : "Automatic capture is on for selected file kinds. Projects checks every minute while this page is visible."}
    </p>
  );
}

type ReviewPropsWithScan = Changes & { models?: ProjectModel[] | undefined };

function ReviewList(props: ReviewPropsWithScan) {
  const { scan, apply, recovering } = props;
  if (recovering) return <p role="status">Checking project history and publication…</p>;
  if (apply.error) return <Failure {...externalError(apply.error, "Could not confirm the save. Scan again.")} />;
  if (scan.error)
    return <Failure {...externalError(scan.error, "Could not check for external changes. Scan again.")} />;
  return <ReviewRows {...props} />;
}

function Failure({ code, message }: ReturnType<typeof externalError>) {
  return <Banner code={code}>{message}</Banner>;
}

// Polls must not reset a model choice for an unchanged new file. Other
// decisions, especially confirming a branch, belong to just one scan.
function reviewKey(change: ExternalChange, scan: Changes["scan"]) {
  if (change.kind === "new" && scan.data?.capture) return JSON.stringify(change);
  return `${scan.dataUpdatedAt}:${change.path}`;
}

function ReviewRows({ scan, apply, save, models }: ReviewPropsWithScan) {
  const automatic = !!scan.data?.capture;
  if (scan.isFetching && !automatic) return <p role="status">Scanning working copies…</p>;
  const disabled = apply.isPending || scan.isFetching;
  return (
    <>
      <p role="status" className="library-file-meta">
        {reviewStatus(scan, apply.isPending)}
      </p>
      {scan.data?.changes.map((change) => (
        <ChangeRow key={reviewKey(change, scan)} change={change} disabled={disabled} models={models} save={save} />
      ))}
    </>
  );
}

function reviewStatus(scan: Changes["scan"], applying: boolean) {
  if (scan.isFetching) return "Scanning working copies…";
  if (applying) return "Applying change…";
  if (!scan.data?.changes.length) return "No external changes.";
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
    pending: "Pending: the file may be busy, too new or empty. Scan again later.",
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
