import { useId, useState } from "react";
import { Button } from "../../ui";
import type { ProjectFile } from "../data/file-api";
import { LibraryReadError, type Project, projectDownload } from "../data/library-api";
import { fileCount, projectDescription, projectPlates, projectSize, projectSource } from "../data/project-presentation";
import { useProject, useProjectFiles } from "../data/use-library";
import { FileHistory, RevisionFacts } from "./file-history";
import { MoveProject } from "./move-project";
import { BackToLibrary, LibraryHeading, LibraryReadFeedback, ProjectMissing } from "./parts";
import { ProjectCover } from "./project-cover";
import { FileAction } from "./save-file";

export function ProjectDetail({ id, focus }: { id: string; focus: boolean }) {
  const project = useProject(id);
  if (isMissingProject(project)) return <ProjectMissing focus={focus} />;
  return (
    <>
      <div>
        <BackToLibrary />
      </div>
      {project.isLoadingError ? <LibraryHeading title="Project" focus={focus} /> : null}
      <LibraryReadFeedback
        query={project}
        loading="Loading project…"
        failure="Could not load this project."
        stale="Could not refresh this project. The details shown may be out of date."
      />
      {project.data ? <ProjectRecord project={project.data} focus={focus} /> : null}
    </>
  );
}

function isMissingProject({ isLoadingError, error }: ReturnType<typeof useProject>) {
  return isLoadingError && error instanceof LibraryReadError && error.status === 404;
}

function ProjectRecord({ project, focus }: { project: Project; focus: boolean }) {
  const description = projectDescription(project);
  const aboutId = useId();
  return (
    <>
      <div className="library-hero">
        <ProjectCover project={project} />
        <ProjectAttribution project={project} focus={focus} />
      </div>
      <ProjectFiles project={project} />
      {description ? (
        <section className="library-about" aria-labelledby={aboutId}>
          <h3 id={aboutId} className="library-section-title">
            About this project
          </h3>
          <p>{description}</p>
        </section>
      ) : null}
    </>
  );
}

function ProjectAttribution({ project, focus }: { project: Project; focus: boolean }) {
  const source = projectSource(project.source_url);
  return (
    <div className="library-attribution">
      <div className="library-tags">
        <span>{source.name}</span>
        <span>3MF</span>
      </div>
      <LibraryHeading
        title={project.title}
        focus={focus}
        detail={project.creator ? `by ${project.creator}` : undefined}
      />
      {source.href ? (
        <a className="library-text-link" href={source.href} target="_blank" rel="noreferrer">
          View on {source.name} <span aria-hidden="true">↗</span>
        </a>
      ) : null}
      {project.license ? (
        <dl className="library-license">
          <dt className="project-label">License</dt>
          <dd>{project.license}</dd>
        </dl>
      ) : null}
      <ProjectStorage project={project} />
    </div>
  );
}

function ProjectStorage({ project }: { project: Project }) {
  return (
    <div className="project-chips">
      <span className="project-label">Storage location</span>
      <strong>{project.location_name}</strong>
      {project.can_move ? <MoveProject key={project.location_id} project={project} /> : null}
    </div>
  );
}

function ProjectFiles({ project }: { project: Project }) {
  const filesId = useId();
  const history = useProjectFiles(project);
  const files = history.data ?? [];
  const imported = files.find((file) => file.revisions[0]?.id === project.revision_id);
  return (
    <section className="library-files" aria-labelledby={filesId}>
      <header className="project-result-heading">
        <h3 id={filesId} className="library-section-title">
          Files
        </h3>
        <div className="project-chips">
          <p>{fileCount(history.data?.length ?? project.file_count)}</p>
          {history.data && <FileAction project={project} />}
        </div>
      </header>
      {project.file_count !== undefined && (
        <LibraryReadFeedback
          query={history}
          loading="Loading project files…"
          failure="Could not load project files."
          stale="Could not refresh project files. The revision history may be out of date."
        />
      )}
      <ImportedFile project={project} file={imported} />
      {files
        .filter((file) => file !== imported)
        .map((file) => (
          <div key={file.id} className="card library-file">
            <FileHistory project={project} file={file} />
          </div>
        ))}
    </section>
  );
}

function ImportedFile({ project, file }: { project: Project; file?: ProjectFile }) {
  return (
    <div className="card library-file">
      <div className="project-result-heading">
        <div>
          <FileHeading project={project} />
          {file && <RevisionFacts file={file} revision={file.revisions[0]} />}
        </div>
        {file && <FileAction project={project} parent={{ revision: file.revisions[0], number: 1 }} />}
      </div>
      <OriginalDownload project={project} />
      <RebuiltDownload project={project} />
      {file && <FileHistory project={project} file={file} />}
    </div>
  );
}

function RebuiltDownload({ project }: { project: Project }) {
  const rebuiltId = useId();
  return (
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
  );
}

function FileHeading({ project }: { project: Project }) {
  const profile = project.details?.profile_title?.trim();
  const facts = [
    profile && project.file_name,
    "Revision 1",
    !project.original && projectSize(project.details?.file_size),
    projectPlates(project.details?.plate_count),
  ];
  return (
    <div>
      <h4 className="library-subtitle">{profile || project.file_name}</h4>
      <p className="library-file-meta">{facts.filter(Boolean).join(" · ")}</p>
    </div>
  );
}

function OriginalDownload({ project }: { project: Project }) {
  const originalId = useId();
  const { original } = project;
  if (!original) return null;
  const label = original.file_name === project.file_name ? "the imported 3MF" : original.file_name;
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
