import { useId } from "react";
import { Banner, Button } from "../../ui";
import { LibraryReadError, type Project, projectApi } from "../data/library-api";
import { readyForReview, type useWorkingDirectory } from "../data/working-directory";
import { ExternalChanges } from "./external-changes";
import "./working-directory.css";

type Publication = ReturnType<typeof useWorkingDirectory>;

const statusText = {
  publishing: "Publishing…",
  unavailable: "Status unavailable",
  ready: "Up to date at last publish",
  pending: "Update pending",
};

function statusOf({ status, publish }: Publication): keyof typeof statusText {
  if (publish.isPending) return "publishing";
  if (status.isError) return "unavailable";
  return status.data?.ready ? "ready" : "pending";
}

export function WorkingDirectory({ project, status, publish }: PanelProps) {
  if (status.isPending || status.data === null) return null;
  return (
    <>
      <DirectoryPanel project={project} status={status} publish={publish} />
      {canScan(project, status) && <ExternalChanges project={project} />}
    </>
  );
}

function canScan(project: Project, { data, isSuccess, isFetchedAfterMount }: Publication["status"]) {
  if (!isSuccess || !isFetchedAfterMount) return false;
  return project.can_move === true && readyForReview(data, project.location_id);
}

type PanelProps = Publication & { project: Project };

function DirectoryPanel({ project, status, publish }: PanelProps) {
  const title = useId();
  const data = status.data;
  const state = statusOf({ status, publish });
  if (data && data.location_id !== project.location_id) {
    return (
      <section aria-label="Working directory">
        <Banner code="location_changed">
          The storage location has changed. Reload this project to see its working directory.
        </Banner>
      </section>
    );
  }
  return (
    <section className="working-directory" aria-labelledby={title}>
      <header className="project-chips">
        <h3 id={title} className="library-subtitle">
          Working directory
        </h3>
        <span role="status" data-state={state}>
          {statusText[state]}
        </span>
      </header>
      {data && (
        <dl>
          <dt className="project-label">Relative path</dt>
          <dd>{data.directory}</dd>
        </dl>
      )}
      <p className="library-file-meta">
        project.json lists the current files at the last publish. Revision policies can automatically save settled edits
        to tracked copies during scans while a writer has this project in view. Writers review other changes to editable
        copies. Browser uploads use revision suffixes so they don’t overwrite edits. Your history is safe.
      </p>
      <DirectoryActions project={project} status={status} publish={publish} />
    </section>
  );
}

function canPublish({ project, status }: PanelProps) {
  return project.can_move && (!status.data?.ready || status.isError);
}

function DirectoryActions(props: PanelProps) {
  const { project, status } = props;
  return (
    <div className="project-chips">
      {status.data?.published && (
        <a className="library-text-link" href={`${projectApi(project.id)}/project.json`} download>
          Download project.json
        </a>
      )}
      {canPublish(props) && <PublishDirectory {...props} />}
    </div>
  );
}

function PublishDirectory({ status, publish }: Publication) {
  return (
    <>
      <Button type="button" variant="secondary" disabled={publish.isPending} onClick={() => publish.mutate()}>
        {status.data?.published ? "Retry update" : "Prepare working directory"}
      </Button>
      {publish.isError && <PublishFailure error={publish.error} />}
    </>
  );
}

function PublishFailure({ error }: { error: Error }) {
  if (error instanceof LibraryReadError && error.status === 409) {
    return <Banner code="file_blocks">An existing file blocks publication. Move it aside and try again.</Banner>;
  }
  return <Banner code="unavailable">The working directory is unavailable. Try again later.</Banner>;
}
