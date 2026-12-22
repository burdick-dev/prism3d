import { Fragment, type ReactNode, useId, useState } from "react";
import { Button } from "../../ui";
import { RevisionMap, revisionGroups } from "../browser/revision-map";
import type { FileRevision, ProjectFile } from "../data/file-api";
import { type Project, projectDownload } from "../data/library-api";
import { isPrintProject, projectPlates, projectSize } from "../data/project-presentation";
import { PreviewAction } from "../preview/preview-action";
import { TraceAction } from "../trace/trace-action";
import { Lineage, useLineage } from "./lineage";
import { RecordInputs } from "./record-inputs";
import { RevisionOrigin } from "./revision-credit";
import { RetentionPreview, RevisionPin } from "./revision-retention";
import { FileAction } from "./save-file";

const saved = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

function RevisionFacts({ file, revision }: { file: ProjectFile; revision: FileRevision }) {
  const kind = file.kind.charAt(0).toUpperCase() + file.kind.slice(1);
  const size = revision.origin !== "manual_import" && projectSize(revision.size);
  return (
    <p className="library-file-meta">
      {[kind, size].filter(Boolean).join(" · ")} ·{" "}
      <time dateTime={revision.saved_at}>{saved.format(new Date(revision.saved_at))}</time>
    </p>
  );
}

type InProject = { project: Project; file: ProjectFile };
type FileProps = InProject & { path?: string | undefined; latest?: boolean | undefined; children?: ReactNode };
type RowProps = InProject & { revision: FileRevision; number: number; parent?: number | undefined };

export function FileHistory({ project, file, path, latest, children }: FileProps) {
  const numbers = new Map(file.revisions.map(({ id }, index) => [id, index + 1]));
  return (
    <div className="card library-file">
      {path && (
        <p className="published-path">
          <span className="project-label">Published path</span> <bdi>{path}</bdi>
        </p>
      )}
      <RevisionMap file={file} numbers={numbers} />
      {revisionGroups(file, latest).map(({ session, start, revisions }) => {
        const rows = revisions.map((revision, index) => (
          <RevisionRow
            key={revision.id}
            project={project}
            file={file}
            revision={revision}
            number={start + index}
            parent={numbers.get(revision.parent_revision_id ?? "")}
          />
        ));
        if (!session) return <Fragment key={revisions[0]?.id}>{rows}</Fragment>;
        return (
          <fieldset key={revisions[0]?.id} className="revision-session">
            <legend className="project-label">Session from revision {session}</legend>
            {rows}
          </fieldset>
        );
      })}
      {children}
    </div>
  );
}

function RevisionRow({ project, file, revision, number, parent }: RowProps) {
  const label = `${revision.file_name}, revision ${number}`;
  const imported = revision.id === project.revision_id;
  return (
    <fieldset className="library-revision" id={`revision-${revision.id}`} aria-label={label} tabIndex={-1}>
      <div className="project-result-heading">
        <div>
          {imported ? (
            <FileHeading project={project} origin={revision.origin} />
          ) : (
            <UploadHeading revision={revision} number={number} parent={parent} />
          )}
          <RevisionFacts file={file} revision={revision} />
          <RetentionPreview revision={revision} />
          {!imported && <RevisionDetails file={file} revision={revision} label={label} />}
        </div>
        <RevisionActions project={project} revision={revision} number={number} />
      </div>
      <RevisionOrigin revision={revision} label={label} />
      <Lineage revision={revision} />
      {imported && <ImportDownloads project={project} />}
    </fieldset>
  );
}

function FileTitle({ name }: { name: string }) {
  const Heading = useLineage() ? "h5" : "h4";
  return <Heading className="library-subtitle">{name}</Heading>;
}

const originLabels: Partial<Record<FileRevision["origin"], string>> = {
  revision: "From a saved revision",
  attributed_import: "Imported file",
  own_design: "Imported file",
  local_upload: "Local upload",
};

function revisionSummary(number: number, parent?: number, origin?: FileRevision["origin"]) {
  const ancestry = parent ? `From revision ${parent}` : origin && originLabels[origin];
  return [`Revision ${number}`, ancestry].filter(Boolean).join(" · ");
}

function UploadHeading({ revision, number, parent }: Pick<RowProps, "revision" | "number" | "parent">) {
  const name = revision.file_name;
  return (
    <>
      {number === 1 ? <FileTitle name={name} /> : <strong>{name}</strong>}
      <p>{revisionSummary(number, parent, revision.origin)}</p>
      {revision.origin === "external" && <p>External edit</p>}
      {revision.automatic && <p>Captured automatically</p>}
    </>
  );
}

function RevisionActions({ project, revision, number }: Pick<RowProps, "project" | "revision" | "number">) {
  const label = `${revision.file_name}, revision ${number}`;
  const download = projectDownload({ id: project.id, revision_id: revision.id }, "original");
  const lineage = useLineage();
  return (
    <div className="project-chips">
      <PreviewAction project={project} revision={revision} number={number} />
      {revision.id !== project.revision_id && (
        <a className="project-chip" href={download} aria-label={`Download ${label}`} download>
          Download
        </a>
      )}
      {lineage && <LineageActions project={project} revision={revision} number={number} />}
      <FileAction project={project} parent={{ revision, number }} />
      {project.can_move && <RevisionPin id={project.id} revision={revision} label={label} />}
    </div>
  );
}

function LineageActions(props: Pick<RowProps, "project" | "revision" | "number">) {
  return (
    <>
      <TraceAction {...props} />
      <RecordInputs {...props} />
    </>
  );
}

function RevisionDetails({ file, revision, label }: { file: ProjectFile; revision: FileRevision; label: string }) {
  return (
    <details className="library-file-meta" aria-label={`Revision details for ${label}`}>
      <summary aria-label={`Details for ${label}`}>Details</summary>
      <p>File ID: {file.id}</p>
      <p>Revision ID: {revision.id}</p>
      {revision.origin !== "external" && <p>Saved by profile: {revision.saved_by}</p>}
      {revision.sha256 && <p>SHA-256: {revision.sha256}</p>}
    </details>
  );
}

export function ImportedFile({ project }: { project: Project }) {
  return (
    <div className="card library-file">
      <FileHeading project={project} />
      <ImportDownloads project={project} />
    </div>
  );
}

function ImportDownloads({ project }: { project: Project }) {
  const rebuiltId = useId();
  if (!isPrintProject(project)) return <OriginalDownload project={project} />;
  return (
    <>
      <OriginalDownload project={project} />
      <div className="library-file-row">
        <p id={rebuiltId}>Rebuilt from saved parts. The file may differ from the import.</p>
        <a
          className={project.original ? "project-chip" : "project-open"}
          href={projectDownload(project, "rebuilt")}
          aria-describedby={rebuiltId}
          download
        >
          Download 3MF
        </a>
      </div>
    </>
  );
}

function FileHeading({ project, origin }: { project: Project; origin?: FileRevision["origin"] }) {
  const profile = project.details?.profile_title?.trim();
  const facts = [
    profile && project.file_name,
    revisionSummary(1, undefined, origin),
    !project.original && projectSize(project.details?.file_size),
    projectPlates(project.details?.plate_count),
  ];
  return (
    <div>
      <FileTitle name={profile || project.file_name} />
      <p className="library-file-meta">{facts.filter(Boolean).join(" · ")}</p>
    </div>
  );
}

function OriginalDownload({ project }: { project: Project }) {
  const originalId = useId();
  const { original } = project;
  if (!original) return null;
  const samePackage = isPrintProject(project) && original.file_name === project.file_name;
  const label = samePackage ? "the imported 3MF" : original.file_name;
  return (
    <div className="library-file-row">
      <div>
        <p id={originalId}>
          Exact copy of {label} · {projectSize(original.size)}
        </p>
        <OriginalDigest key={original.sha256} sha256={original.sha256} />
      </div>
      <a className="project-open" href={projectDownload(project, "original")} aria-describedby={originalId} download>
        Download original
      </a>
    </div>
  );
}

function OriginalDigest({ sha256 }: { sha256: string }) {
  const [status, setStatus] = useState("");
  async function copy() {
    try {
      await navigator.clipboard.writeText(sha256);
      setStatus("SHA-256 copied.");
    } catch {
      setStatus("Could not copy the SHA-256. Select the value and copy it manually.");
    }
  }

  return (
    <details className="library-file-meta">
      <summary>SHA-256</summary>
      <div className="project-chips">
        <span>{sha256}</span>
        <Button type="button" className="project-chip" onClick={() => void copy()}>
          Copy SHA-256
        </Button>
        <p role="status">{status}</p>
      </div>
    </details>
  );
}
