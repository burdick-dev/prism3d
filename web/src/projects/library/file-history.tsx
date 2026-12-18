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
    const parent = revision.parent_revision_id && numbers.get(revision.parent_revision_id);
    const label = `${revision.file_name}, revision ${index + 1}`;
    const download = projectDownload({ id: project.id, revision_id: revision.id }, "original");
    return (
      <div key={revision.id} className={index ? "library-file-row" : "project-result-heading"}>
        <div>
          {index ? <strong>{revision.file_name}</strong> : <h4 className="library-subtitle">{revision.file_name}</h4>}
          <p>
            Revision {index + 1} · {parent ? `From revision ${parent}` : "Local upload"}
          </p>
          <RevisionFacts file={file} revision={revision} />
          <details className="library-file-meta" aria-label={`Revision details for ${label}`}>
            <summary aria-label={`Details for ${label}`}>Details</summary>
            <p>File ID: {file.id}</p>
            <p>Revision ID: {revision.id}</p>
            <p>Saved by profile: {revision.saved_by}</p>
            {revision.sha256 && <p>SHA-256: {revision.sha256}</p>}
          </details>
        </div>
        <div className="project-chips">
          <a className="project-chip" href={download} aria-label={`Download ${label}`} download>
            Download
          </a>
          <FileAction project={project} parent={{ revision, number: index + 1 }} />
        </div>
      </div>
    );
  });
}
