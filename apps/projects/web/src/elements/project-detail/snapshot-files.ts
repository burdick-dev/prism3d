import { html, nothing } from "lit";
import { duplicateNames } from "../../project-files/catalog";
import { revisionCredit } from "../../project-files/credit";
import { type Detail, type Entry, snapshotPath } from "../../project-files/snapshots-api";
import { projectDownload } from "../../screen/library";
import { projectSize } from "../../screen/project-presentation";

type Context = { projectId: string; labels: Map<string, string>; asset: (path: string) => string };
const label = (entry: Entry) => `${entry.file_name}, revision ${entry.revision_number}`;

function groups({ models, files }: Detail) {
  const byModel = new Map<string | null, Entry[]>(models.map(({ id }) => [id, []]));
  const unassigned: Entry[] = [];
  for (const file of files) (byModel.get(file.model_id) ?? unassigned).push(file);
  const result = models.map(({ id, name }) => ({ id, name, files: byModel.get(id) ?? [] }));
  if (unassigned.length) result.push({ id: "project", name: "Project files", files: unassigned });
  return result;
}

export function capturedFiles(snapshot: Detail, asset: Context["asset"]) {
  const files = [...snapshot.files, ...snapshot.dependencies];
  const duplicates = duplicateNames(files.map(label));
  const labels = new Map(
    files.map((entry) => {
      const name = label(entry);
      return [entry.revision_id, duplicates.has(name) ? `${name} · ${entry.revision_id}` : name];
    }),
  );
  const tooLarge = files.length > 1000 || files.reduce((sum, file) => sum + (file.size ?? 0), 0) >= 512 * 1024 * 1024;
  const context = { projectId: snapshot.project_id, labels, asset };
  return html`
    <div class="library-file-row">
      <p class="library-file-meta">The ZIP includes edit parents, saved inputs and the original import. Limit: 1,000 files including dependencies, 512 MiB.</p>
      ${
        tooLarge
          ? html`<p>Too large for a ZIP. Download revisions individually.</p>`
          : html`<a class="project-open" href=${asset(`${snapshotPath(snapshot.project_id, snapshot.id)}/download`)} download>Download ZIP</a>`
      }
    </div>
    ${groups(snapshot).map(({ name, files }) => group(name, files, context))}
    ${snapshot.dependencies.length ? group("Dependencies", snapshot.dependencies, context) : nothing}`;
}

function group(name: string, files: Entry[], context: Context) {
  return html`<section aria-label=${name}>
    <h5 class="library-subtitle">${name}</h5>
    ${!files.length ? html`<p class="library-file-meta">No files.</p>` : nothing}
    ${files.map((entry) => revision(entry, context))}
  </section>`;
}

function revision(entry: Entry, { projectId, labels, asset }: Context) {
  const name = labels.get(entry.revision_id) ?? label(entry);
  const rebuilt = entry.kind === "print" && entry.sha256 === null;
  const href = asset(
    projectDownload({ id: projectId, revision_id: entry.revision_id }, rebuilt ? "rebuilt" : "original"),
  );
  const action = rebuilt ? "Download rebuilt" : "Download";
  const source = entry.derivation;
  const parent = entry.parent_revision_id;
  const inputs = source?.revision_ids.map((id) => labels.get(id) ?? id);
  return html`<div class="library-file-row"><div>
    <strong>${name}</strong><p class="library-file-meta">${entry.kind} · ${projectSize(entry.size) ?? "Size unknown"}</p>
    ${rebuilt ? html`<p>Rebuilt from parts. This may differ from the imported 3MF.</p>` : nothing}
    ${parent ? html`<p>Edited from: ${labels.get(parent) ?? parent}</p>` : nothing}
    ${inputs ? html`<p>Made from: ${[inputs.join("; "), source?.tool, source?.settings].filter(Boolean).join(" · ")}</p>` : nothing}
    ${revisionCredit(entry.attribution, name)}
  </div><a class="project-chip" href=${href} aria-label=${`${action} ${name}`} download>${action}</a></div>`;
}
