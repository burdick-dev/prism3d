import { useState } from "react";
import { type Project, projectCover } from "../data/library-api";
import { projectKind } from "../data/project-presentation";
import { discoveryPreview } from "../data/web-url";

export function ProjectCover({ project, thumbnail = false }: { project: Project; thumbnail?: boolean }) {
  const [failed, setFailed] = useState<string[]>([]);
  const source = availableCoverSource(project, failed);
  return (
    <div className="library-cover">
      {source ? (
        <img
          key={source}
          src={source}
          alt={`Cover for ${project.title}`}
          loading={thumbnail ? "lazy" : undefined}
          decoding="async"
          referrerPolicy="no-referrer"
          onError={() => setFailed((previous) => [...previous, source])}
        />
      ) : (
        <span aria-hidden="true">{projectKind(project)}</span>
      )}
    </div>
  );
}

function availableCoverSource({ id, details, discovery }: Project, failed: string[]) {
  const embedded = details?.has_cover ? projectCover(id) : undefined;
  return [embedded, discoveryPreview(discovery?.thumbnail_url)].find((url) => url && !failed.includes(url));
}
