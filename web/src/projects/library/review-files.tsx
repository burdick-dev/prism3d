import type { ReactNode } from "react";
import { Banner, Button, Field, Select } from "../../ui";
import { useGroupImport } from "../data/group-import";
import { type Entry, member, type Review } from "../data/import-review";
import { fileCount, projectSize } from "../data/project-presentation";
import { type ReviewProps, useReview } from "../data/use-import-review";
import { LIBRARY, navigateProjects, projectAddress } from "../location";
import { Destination } from "./destination";
import { LibraryHeading, LibraryReadFeedback } from "./parts";
import { ReviewRow } from "./review-row";

type Props = ReviewProps & { children: ReactNode };
type State = ReturnType<typeof useReview>;

function label(item: Entry, entries: Entry[]) {
  const path = member(item) ?? item.name;
  if (entries.filter((other) => (member(other) ?? other.name) === path).length === 1) return path;
  return `${path} (file ${entries.indexOf(item) + 1})`;
}

function ProjectChoice({ review, update, library }: ReviewProps) {
  const writable = library.projects.filter((item) => item.can_move);
  const { entries, project } = review;
  function choose(id: string) {
    const project = writable.find((item) => item.id === id);
    update({ ...review, project, entries: entries.map((item) => ({ ...item, target: undefined })) });
  }
  return (
    <>
      {writable.length > 0 && (
        <Select label="Project" value={project?.id ?? ""} onChange={(event) => choose(event.currentTarget.value)}>
          <option value="">New project</option>
          {writable.map((item) => (
            <option key={item.id} value={item.id}>
              {item.title}
            </option>
          ))}
        </Select>
      )}
      {!project && <NewProject review={review} update={update} />}
    </>
  );
}

function NewProject({ review, update }: Pick<ReviewProps, "review" | "update">) {
  const { entries, initial, title } = review;
  return (
    <>
      <Field
        label="Project name"
        value={title}
        maxLength={160}
        hint="Optional. Leave blank to use the initial file’s title or name."
        onChange={(event) => update({ ...review, title: event.currentTarget.value })}
      />
      {entries.length > 1 && (
        <Select
          label="Initial file"
          value={initial}
          onChange={(event) => update({ ...review, initial: event.currentTarget.value })}
        >
          {entries.map((item) => (
            <option key={item.id} value={item.id}>
              {label(item, entries)}
            </option>
          ))}
        </Select>
      )}
    </>
  );
}

function Summary({ entries }: Review) {
  const total = entries.reduce((sum, item) => sum + item.size, 0);
  const zip = entries.find(member);
  const inbox = entries.map(({ source }) => source).find((source) => "kind" in source);
  const duplicate = new Set(entries.map((item) => item.name.toLowerCase())).size !== entries.length;
  return (
    <>
      <p className="project-label">Selected files</p>
      <h3 className="library-subtitle">
        {fileCount(entries.length)} · {projectSize(total)}
      </h3>
      {zip && <p>All files from {zip.source.file.name} stay together. Remove the ZIP to change its contents.</p>}
      {inbox && (
        <p>
          {inbox.file.name} is already on the server in {inbox.inbox}. The original stays there.
        </p>
      )}
      {duplicate && <p role="status">Duplicate names stay separate. Check each placement before saving.</p>}
    </>
  );
}

export function ReviewActions({
  save,
  ready,
  submit,
  cancel,
}: Pick<State, "save" | "ready" | "submit"> & { cancel?: (() => void) | undefined }) {
  return (
    <div className="project-chips">
      {save.canRetry ? (
        <Button type="button" onClick={save.retry}>
          {save.retryLabel}
        </Button>
      ) : (
        <Button type="button" disabled={!ready} onClick={submit}>
          Save to Library
        </Button>
      )}
      <Button
        type="button"
        variant="secondary"
        disabled={save.pending}
        onClick={cancel ?? (() => navigateProjects(LIBRARY, true))}
      >
        {save.locked && !cancel ? "Back to Library" : "Cancel"}
      </Button>
    </div>
  );
}

function RefreshDestination({ project, query, choice }: State) {
  const refresh = project ? () => void query.refetch() : choice.refresh;
  return (
    <Button type="button" variant="secondary" onClick={refresh}>
      {project ? "Refresh project" : "Refresh locations"}
    </Button>
  );
}

function SaveFeedback(state: State) {
  const { save } = state;
  if (save.pending) return <p role="status">Saving to Library…</p>;
  if (!save.error) return null;
  return (
    <>
      <Banner code={save.code}>{save.error}</Banner>
      {!save.locked && <RefreshDestination {...state} />}
    </>
  );
}

function SavePanel(state: State) {
  const { project, choice, disabled, changed, result } = state;
  return (
    <aside className="card intake-panel">
      <p className="project-label">Details</p>
      <h3 className="library-subtitle">Where files go</h3>
      {project ? (
        <>
          <p>
            Save to <strong>{project.location_name}</strong>
          </p>
          <p>You can add files only to a private project.</p>
        </>
      ) : (
        <>
          <Destination choice={choice} label="Save to" disabled={disabled} />
          <p>Only you can access this new project in Library.</p>
        </>
      )}
      {result.files.size > 0 && <p>Saving uploads the selected files and any ZIP to the Projects server.</p>}
      <p>Each new file has its own history. Credit and license details are optional.</p>
      {changed && <Banner>Your profile changed. Return to Library and start a new review.</Banner>}
      <SaveFeedback {...state} />
      <ReviewActions {...state} />
    </aside>
  );
}

function FileRows({ review, history, project, query, result, change, remove }: State) {
  if (project && !history)
    return (
      <LibraryReadFeedback
        query={query}
        loading="Checking project files…"
        failure="Could not load this project’s files."
      />
    );
  return review.entries.map((item) => (
    <ReviewRow
      key={item.id}
      item={item}
      label={label(item, review.entries)}
      initial={!project && item.id === review.initial}
      history={history}
      target={result.targets.get(item.id) ?? { type: "project" }}
      invalid={result.blocked.includes(item.id)}
      change={change}
      remove={() => remove(item)}
    />
  ));
}

export function ReviewFiles(props: Props) {
  const save = useGroupImport((id) => navigateProjects(projectAddress(id), true));
  return <ReviewForm {...props} save={save} />;
}

export function ReviewForm(props: Props & { save: ReturnType<typeof useGroupImport> }) {
  const state = useReview(props, props.save);
  const { review, children } = props;
  return (
    <>
      <LibraryHeading title={review.entries.length > 1 ? "Save files to Library" : "Save to Library"} focus />
      <form className="intake-grid" aria-label="Review import" noValidate onSubmit={(event) => event.preventDefault()}>
        <fieldset className="card intake-panel" disabled={state.disabled}>
          <Summary {...review} />
          <ProjectChoice {...props} />
          <FileRows {...state} />
          {state.result.invalidPlacement && (
            <Banner>Choose only one update per file and check the selected revisions.</Banner>
          )}
          {!state.save.locked && children}
        </fieldset>
        <SavePanel {...state} />
      </form>
    </>
  );
}
