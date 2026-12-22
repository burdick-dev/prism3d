import type { FileRevision, ProjectFile } from "../data/file-api";
import { tips } from "./catalog";

type Group = { session?: number | null | undefined; start: number; revisions: FileRevision[] };

export function revisionGroups(file: ProjectFile, latest = false): Group[] {
  if (latest) return [{ start: file.revisions.length, revisions: file.revisions.slice(-1) }];
  return sessions(file.revisions);
}

function sessions(revisions: FileRevision[]) {
  const groups: Group[] = [];
  for (const [index, revision] of revisions.entries()) {
    const last = groups.at(-1);
    if (last && last.session === revision.session) last.revisions.push(revision);
    else groups.push({ session: revision.session, start: index + 1, revisions: [revision] });
  }
  return groups;
}

export function RevisionMap({ file, numbers }: { file: ProjectFile; numbers: Map<string, number> }) {
  if (file.revisions.length < 2) return null;
  const ends = new Set(tips(file));
  return (
    <nav className="revision-map" aria-label={`Revision map for ${file.file_name}`}>
      {file.revisions.map((revision, index) => {
        const parent = numbers.get(revision.parent_revision_id ?? "");
        const tip = ends.has(revision);
        return (
          <RevisionLink
            key={revision.id}
            id={revision.id}
            number={index + 1}
            parent={parent}
            tip={tip}
            pinned={!!revision.pinned}
          />
        );
      })}
    </nav>
  );
}

type LinkProps = { id: string; number: number; parent?: number | undefined; tip: boolean; pinned: boolean };

function RevisionLink({ id, number, parent, tip, pinned }: LinkProps) {
  const label = revisionLabel(number, parent, tip, pinned);
  return (
    <a href={`#revision-${id}`} aria-label={label} title={label} data-tip={tip}>
      {parent && <small>r{parent} → </small>}
      <strong>r{number}</strong>
      {tip && " · Tip"}
      {pinned && " · Pinned"}
    </a>
  );
}

function revisionLabel(number: number, parent: number | undefined, tip: boolean, pinned: boolean) {
  return [`Revision ${number}`, parent && `from ${parent}`, tip && "tip", pinned && "pinned"]
    .filter(Boolean)
    .join(", ");
}
