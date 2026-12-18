import type { FileRevision, ProjectFile } from "../data/file-api";
import { type Project, projectDownload } from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { FileAction } from "./save-file";

const saved = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

export function RevisionFacts({ file, revision }: { file: ProjectFile; revision: FileRevision }) {
  const kind = file.kind[0].toUpperCase() + file.kind.slice(1);
  const size = revision.origin !== "manual_import" && projectSize(revision.size);
  return (
    <p className="library-file-meta">
      {[kind, size].filter(Boolean).join(" · ")} ·{" "}
      <time dateTime={revision.saved_at}>{saved.format(new Date(revision.saved_at))}</time>
    </p>
  );
}

export function FileHistory({ project, file }: { project: Project; file: ProjectFile }) {
  const numbers = new Map(file.revisions.map(({ id }, index) => [id, index + 1]));
  return file.revisions.map((revision, index) => {
    // The imported revision already has its own heading and download choices.
    if (revision.id === project.revision_id) return null;
    const parent = revision.parent_revision_id ? numbers.get(revision.parent_revision_id) : undefined;
    return (
      <RevisionRow
        key={revision.id}
        project={project}
        file={file}
        revision={revision}
        number={index + 1}
        parent={parent}
      />
    );
  });
}

type RowProps = { project: Project; file: ProjectFile; revision: FileRevision; number: number; parent?: number };

function RevisionRow({ project, file, revision, number, parent }: RowProps) {
  const label = `${revision.file_name}, revision ${number}`;
  const download = projectDownload({ id: project.id, revision_id: revision.id }, "original");
  return (
    <div className={number === 1 ? "project-result-heading" : "library-file-row"}>
      <div>
        {number === 1 ? (
          <h4 className="library-subtitle">{revision.file_name}</h4>
        ) : (
          <strong>{revision.file_name}</strong>
        )}
        <p>
          Revision {number} · {parent ? `From revision ${parent}` : "Local upload"}
        </p>
        <RevisionFacts file={file} revision={revision} />
        <RevisionDetails file={file} revision={revision} label={label} />
      </div>
      <div className="project-chips">
        <a className="project-chip" href={download} aria-label={`Download ${label}`} download>
          Download
        </a>
        <FileAction project={project} parent={{ revision, number }} />
      </div>
    </div>
  );
}

function RevisionDetails({ file, revision, label }: { file: ProjectFile; revision: FileRevision; label: string }) {
  return (
    <details className="library-file-meta" aria-label={`Revision details for ${label}`}>
      <summary aria-label={`Details for ${label}`}>Details</summary>
      <p>File ID: {file.id}</p>
      <p>Revision ID: {revision.id}</p>
      <p>Saved by profile: {revision.saved_by}</p>
      {revision.sha256 && <p>SHA-256: {revision.sha256}</p>}
    </details>
  );
}
