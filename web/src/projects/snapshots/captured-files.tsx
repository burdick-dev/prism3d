import { type ReactNode, useId } from "react";
import { duplicateNames } from "../browser/catalog";
import { projectDownload } from "../data/library-api";
import { projectSize } from "../data/project-presentation";
import { RevisionCredit } from "../library/revision-credit";
import { type Detail, type Entry, snapshotPath } from "./api";

function groups({ models, files }: Detail) {
  const byModel = new Map<string | null, Entry[]>(models.map(({ id }) => [id, []]));
  const unassigned: Entry[] = [];
  for (const file of files) (byModel.get(file.model_id) ?? unassigned).push(file);
  const result = models.map(({ id, name }) => ({ id, name, entries: byModel.get(id) ?? [] }));
  if (unassigned.length) result.push({ id: "project", name: "Project files", entries: unassigned });
  return result;
}

export function CapturedFiles({ snapshot }: { snapshot: Detail }) {
  const { project_id, dependencies } = snapshot;
  const revisions = revisionLabels([...snapshot.files, ...dependencies]);
  return (
    <>
      <SnapshotAction snapshot={snapshot} action="zip_export">
        <Archive snapshot={snapshot} />
      </SnapshotAction>
      {groups(snapshot).map(({ id, name, entries }) => (
        <Group key={id} name={name} projectId={project_id} entries={entries} revisions={revisions} />
      ))}
      {dependencies.length > 0 && (
        <Group name="Dependencies" projectId={project_id} entries={dependencies} revisions={revisions} />
      )}
    </>
  );
}

type Action = "zip_export" | "restore";

function effectiveUse({ permissions }: Entry, action: Action) {
  const declared = permissions?.uses[action] ?? "unknown";
  if (declared === "allowed" && permissions?.in_scope === false) return "unknown";
  return declared;
}

function affectedRevision(snapshot: Detail, action: Action) {
  const matches = (entry: Entry) => effectiveUse(entry, action) === snapshot[action];
  const dependency = snapshot.dependencies.find(matches);
  const entry = dependency ?? snapshot.files.find(matches);
  if (!entry) return "Check selected files and historical dependencies.";
  const names = revisionLabels([...snapshot.files, ...snapshot.dependencies]);
  return `${dependency ? "Historical dependency" : "Selected file"}: ${names.get(entry.revision_id)}.`;
}

type ActionProps = { snapshot: Detail; action: Action; children: ReactNode };

export function SnapshotAction({ snapshot, action, children }: ActionProps) {
  const state = snapshot[action];
  if (state !== "restricted" && state !== "unknown") return children;
  const name = action === "zip_export" ? "ZIP export" : "Restore";
  return (
    <p>
      {name} unavailable: permission is {state}. {affectedRevision(snapshot, action)}
    </p>
  );
}

function Archive({ snapshot }: { snapshot: Detail }) {
  const files = [...snapshot.files, ...snapshot.dependencies];
  const bytes = files.reduce((sum, file) => sum + (file.size ?? 0), 0);
  const tooLarge = files.length > 1000 || bytes >= 512 * 1024 * 1024;
  return (
    <div className="library-file-row">
      <p className="library-file-meta">
        Check older revisions before sharing. The ZIP includes edit parents, saved inputs and the original import.
        Limit: 1,000 files including dependencies, 512 MiB.
      </p>
      {tooLarge ? (
        <p>Too large for a ZIP. Download revisions individually.</p>
      ) : (
        <a className="project-open" href={`${snapshotPath(snapshot.project_id, snapshot.id)}/download`} download>
          Download ZIP
        </a>
      )}
    </div>
  );
}

type Context = { projectId: string; revisions: Map<string, string> };

function Group({ name, entries, ...context }: Context & { name: string; entries: Entry[] }) {
  const title = useId();
  return (
    <section aria-labelledby={title}>
      <h5 id={title} className="library-subtitle">
        {name}
      </h5>
      {!entries.length && <p className="library-file-meta">No files.</p>}
      {entries.map((entry) => (
        <Revision key={entry.revision_id} entry={entry} {...context} />
      ))}
    </section>
  );
}

const label = (entry: Entry) => `${entry.file_name}, revision ${entry.revision_number}`;

function revisionLabels(entries: Entry[]) {
  const duplicates = duplicateNames(entries.map(label));
  return new Map(
    entries.map((entry) => {
      const name = label(entry);
      return [entry.revision_id, duplicates.has(name) ? `${name} · ${entry.revision_id}` : name];
    }),
  );
}

function Sources({ entry, revisions }: Pick<Context, "revisions"> & { entry: Entry }) {
  const inputs = entry.derivation?.revision_ids.map((id) => revisions.get(id) ?? id);
  const { tool, settings } = entry.derivation ?? {};
  return (
    <>
      {entry.parent_revision_id && <p>Edited from: {revisions.get(entry.parent_revision_id)}</p>}
      {inputs && <p>Made from: {[inputs.join("; "), tool, settings].filter(Boolean).join(" · ")}</p>}
    </>
  );
}

function capturedDownload(projectId: string, entry: Entry) {
  const rebuilt = entry.kind === "print" && entry.sha256 === null;
  const href = projectDownload({ id: projectId, revision_id: entry.revision_id }, rebuilt ? "rebuilt" : "original");
  const action = rebuilt ? "Download rebuilt" : "Download";
  return { rebuilt, href, action };
}

function Revision({ projectId, entry, revisions }: Context & { entry: Entry }) {
  const { rebuilt, href, action } = capturedDownload(projectId, entry);
  const name = revisions.get(entry.revision_id) ?? label(entry);
  return (
    <div className="library-file-row">
      <div>
        <strong>{name}</strong>
        <p className="library-file-meta">
          {entry.kind} · {projectSize(entry.size) ?? "Size unknown"}
        </p>
        {rebuilt && <p>Rebuilt from parts. This may differ from the imported 3MF.</p>}
        <Sources entry={entry} revisions={revisions} />
        <RevisionCredit revision={entry} label={name} />
      </div>
      <a className="project-chip" href={href} aria-label={`${action} ${name}`} download>
        {action}
      </a>
    </div>
  );
}
