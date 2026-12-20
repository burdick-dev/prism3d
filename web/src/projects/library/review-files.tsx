import { skipToken, useQuery } from "@tanstack/react-query";
import { type ReactNode, useId } from "react";
import { Banner, Button, Field, Select } from "../../ui";
import { getProjectFiles } from "../data/file-api";
import { useGroupImport } from "../data/group-import";
import { type Entry, member, type Review, reviewPlan } from "../data/import-review";
import { getProject, type Library } from "../data/library-api";
import { fileCount, projectSize } from "../data/project-presentation";
import { useDestination } from "../data/use-destination";
import { LIBRARY, navigateProjects, projectAddress } from "../location";
import { Destination } from "./destination";
import { LibraryHeading, LibraryReadFeedback } from "./parts";
import { ReviewRow } from "./review-row";

type Props = {
  library: Library;
  scope?: string;
  review: Review;
  update: (next?: Review) => void;
  reading: boolean;
  children: ReactNode;
};

function label(item: Entry, entries: Entry[]) {
  const path = member(item) ?? item.name;
  if (entries.filter((other) => (member(other) ?? other.name) === path).length === 1) return path;
  return `${path} (file ${entries.indexOf(item) + 1})`;
}

function ProjectChoice({ review, update, library }: Props) {
  const writable = library.projects.filter((item) => item.can_move);
  const { entries, project, initial, title } = review;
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
      {!project && (
        <Field
          label="Project name"
          value={title}
          maxLength={160}
          hint="Optional. Leave blank to use the initial file’s title or name."
          onChange={(event) => update({ ...review, title: event.currentTarget.value })}
        />
      )}
      {!project && entries.length > 1 && (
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
  const inbox = entries.find(({ source }) => "kind" in source);
  const duplicate = new Set(entries.map((item) => item.name.toLowerCase())).size !== entries.length;
  return (
    <>
      <p className="project-label">Selected files</p>
      <h3 className="library-subtitle">
        {fileCount(entries.length)} · {projectSize(total)}
      </h3>
      {zip && <p>All files from {zip.source.file.name} stay together. Remove the ZIP to change its contents.</p>}
      {inbox && "kind" in inbox.source && (
        <p>
          {inbox.name} is already on the server in {inbox.source.inbox}. The original stays there.
        </p>
      )}
      {duplicate && <p role="status">Duplicate names stay separate. Check each placement before saving.</p>}
    </>
  );
}

function ReviewActions({ save, ready, submit }: Pick<ReturnType<typeof useReview>, "save" | "ready" | "submit">) {
  return (
    <>
      {save.error && <Banner>{save.error}</Banner>}
      {save.pending && <p role="status">Saving to Library…</p>}
      <div className="project-chips">
        {save.locked && !save.pending ? (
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
          onClick={() => navigateProjects(LIBRARY, true)}
        >
          {save.locked ? "Back to Library" : "Cancel"}
        </Button>
      </div>
    </>
  );
}

// A review uses one history snapshot. A focus event must not silently rebase
// the person's chosen revisions onto a newer generation.
async function snapshot(id: string, signal: AbortSignal) {
  const [project, history] = await Promise.all([getProject(id, signal), getProjectFiles(id, signal)]);
  if (project.id !== id || !project.can_move || history.generation === undefined) {
    throw new Error("This project is no longer available for import.");
  }
  return { project, history };
}

function useHistory(id?: string) {
  const visit = useId();
  return useQuery({
    queryKey: ["intake-history", visit, id],
    queryFn: id ? ({ signal }) => snapshot(id, signal) : skipToken,
    staleTime: Infinity,
    gcTime: 0,
    networkMode: "always",
  });
}

function remove({ review, update }: Props, removed: Entry) {
  const entries = review.entries.filter((item) => item !== removed && !(member(removed) && member(item)));
  if (!entries.length) return update();
  const initial = entries.some((item) => item.id === review.initial) ? review.initial : entries[0].id;
  update({ ...review, entries, initial });
}

function useReview({ library, review, reading, scope }: Props) {
  const save = useGroupImport((id) => navigateProjects(projectAddress(id), true));
  const choice = useDestination({ locked: save.locked || !!review.project });
  const query = useHistory(review.project?.id);
  const current = query.isSuccess && !query.isFetching ? query.data : undefined;
  const history = current?.history;
  const project = current?.project ?? review.project;
  const result = reviewPlan({ ...review, project }, choice.destination?.id, history);
  const changed = !scope || scope !== library.importScope;
  const ready = !!result.plan && !changed && !reading && !save.locked;
  function submit() {
    if (ready && result.plan && scope) save.submit(result.plan, result.files, scope);
  }
  return { save, ready, submit, choice, changed, result, query, history, project };
}

export function ReviewFiles(props: Props) {
  const { review, update, children, reading } = props;
  const { entries, initial } = review;
  const { save, ready, submit, choice, changed, result, query, history, project } = useReview(props);
  const disabled = reading || save.locked;
  function change(item: Entry) {
    update({ ...review, entries: entries.map((row) => (row.id === item.id ? item : row)) });
  }
  return (
    <>
      <LibraryHeading title={entries.length > 1 ? "Save files to Library" : "Save to Library"} focus />
      <form className="intake-grid" aria-label="Review import" noValidate onSubmit={(event) => event.preventDefault()}>
        <fieldset className="card intake-panel" disabled={disabled}>
          <Summary {...review} />
          <ProjectChoice {...props} />
          {project && (
            <LibraryReadFeedback
              query={query}
              loading="Checking project files…"
              failure="Could not load this project’s files."
            />
          )}
          {(!project || history) &&
            entries.map((item) => (
              <ReviewRow
                key={item.id}
                item={item}
                label={label(item, entries)}
                initial={!project && item.id === initial}
                history={history}
                target={result.targets.get(item.id) ?? { type: "project" }}
                invalid={result.blocked.includes(item.id)}
                change={change}
                remove={() => remove(props, item)}
              />
            ))}
          {result.invalidPlacement && (
            <Banner>Choose only one update per file and check the selected revisions.</Banner>
          )}
          {!save.locked && children}
        </fieldset>
        <aside className="card intake-panel">
          <p className="project-label">Details</p>
          <h3 className="library-subtitle">Where files go</h3>
          {project ? (
            <p>
              Save to <strong>{project.location_name}</strong>
            </p>
          ) : (
            <Destination choice={choice} label="Save to" disabled={disabled} />
          )}
          <p>
            {project
              ? "You can add files only to a private project."
              : "Only you can access this new project in Library."}
          </p>
          {result.files.size > 0 && <p>Saving uploads the selected files and any ZIP to the Projects server.</p>}
          <p>Each new file has its own history. Credit and license details are optional.</p>
          {changed && <Banner>Your profile changed. Return to Library and start a new review.</Banner>}
          {save.error && !save.locked && (
            <Button type="button" variant="secondary" onClick={project ? () => void query.refetch() : choice.refresh}>
              {project ? "Refresh project" : "Refresh locations"}
            </Button>
          )}
          <ReviewActions save={save} ready={ready} submit={submit} />
        </aside>
      </form>
    </>
  );
}
