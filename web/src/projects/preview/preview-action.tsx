import { lazy, Suspense } from "react";
import { Banner, Button } from "../../ui";
import type { FileRevision } from "../data/file-api";
import { type Project, projectDownload } from "../data/library-api";
import { isPrintProject } from "../data/project-presentation";
import { useFileDialog } from "../library/file-dialogs";
import { FileForm } from "../library/save-file";
import { formatOf } from "./format";
import "./preview.css";

type Target = { project: Project; revision: FileRevision; number: number };

const Preview = lazy(() =>
  import("./preview")
    .then(({ Preview }) => ({ default: Preview }))
    .catch(() => ({ default: () => <Banner>Could not load the preview. Reload the page.</Banner> })),
);

function legacyPackage(project: Project, revision: FileRevision) {
  return revision.id === project.revision_id && isPrintProject(project) && !project.original;
}

export function PreviewAction({ project, revision, number }: Target) {
  const open = useFileDialog();
  if (!formatOf(revision.file_name)) return <span className="library-file-meta">Preview not supported</span>;
  const title = `Preview ${revision.file_name}, revision ${number}`;

  function preview(dismiss: () => void) {
    const legacy = legacyPackage(project, revision);
    const download = projectDownload({ id: project.id, revision_id: revision.id }, legacy ? "rebuilt" : "original");
    return (
      <FileForm title={title} dismiss={dismiss}>
        <div className="revision-preview">
          <Suspense fallback={<p role="status">Loading preview…</p>}>
            <Preview project={project.id} revision={revision} />
          </Suspense>
        </div>
        <a className="project-chip preview-download" href={download} download>
          {legacy ? "Download 3MF" : "Download original"}
        </a>
      </FileForm>
    );
  }

  return (
    <Button
      type="button"
      className="project-chip"
      aria-label={title}
      aria-haspopup="dialog"
      onClick={() => open(preview, revision.id)}
    >
      Preview
    </Button>
  );
}
