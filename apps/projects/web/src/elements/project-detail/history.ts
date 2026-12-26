import { html, nothing } from "lit";
import { tips } from "../../project-files/catalog";
import {
  type FileRevision,
  type ProjectFile,
  type ProjectHistory,
  revisionChoices,
} from "../../project-files/file-api";
import { type Project, projectDownload } from "../../screen/library";
import { isPrintProject, projectPlates, projectSize } from "../../screen/project-presentation";
import { revisionOrigin } from "./credit";
import { fragmentHref } from "./fragments";
import { detailId, savedDate } from "./ui";

export type RevisionTarget = { revision: FileRevision; number: number };
type Group = { session: number | null | undefined; start: number; revisions: FileRevision[] };

function revisionGroups(file: ProjectFile, latest: boolean): Group[] {
  if (latest) return [{ session: undefined, start: file.revisions.length, revisions: file.revisions.slice(-1) }];
  const groups: Group[] = [];
  for (const [index, revision] of file.revisions.entries()) {
    const last = groups.at(-1);
    if (last && last.session === revision.session) last.revisions.push(revision);
    else groups.push({ session: revision.session, start: index + 1, revisions: [revision] });
  }
  return groups;
}

export interface HistoryView {
  project: Project;
  lineage: ReturnType<typeof indexLineage> | undefined;
  asset(path: string): string;
  actions(target: RevisionTarget): unknown;
  digest(hash: string): unknown;
}

export function indexLineage(history: ProjectHistory) {
  const labels = new Map(revisionChoices(history).map(({ id, label }) => [id, label]));
  const uses = new Map<string, string[]>();
  for (const { revisions } of history.files)
    for (const revision of revisions) {
      for (const source of revision.derivation?.revision_ids ?? []) {
        const outputs = uses.get(source) ?? [];
        outputs.push(revision.id);
        uses.set(source, outputs);
      }
    }
  return { labels, uses };
}

function revisionLinks(label: string, ids: string[] | undefined, labels: ReadonlyMap<string, string>) {
  if (!ids?.length) return nothing;
  return html`<fieldset class="projects-project-detail-revision-links" aria-label=${label}>
    <span class="project-label">${label}</span>
    <div class="projects-project-detail-revision-map">
      ${ids.map((id) => html`<a class="link-chip" href=${fragmentHref("revision", id)}>${labels.get(id) ?? id}</a>`)}
    </div>
  </fieldset>`;
}

function lineage(revision: FileRevision, index: HistoryView["lineage"]) {
  if (!index) return nothing;
  const { derivation } = revision;
  const outputs = index.uses.get(revision.id);
  if (!derivation && !outputs) return nothing;
  const { tool, settings } = derivation ?? {};
  return html`<div class="projects-project-detail-lineage">
    ${revisionLinks("Made from", derivation?.revision_ids, index.labels)}
    ${
      tool || settings
        ? html`<dl>
      ${tool ? html`<dt class="project-label">Tool</dt><dd>${tool}</dd>` : nothing}
      ${settings ? html`<dt class="project-label">Settings</dt><dd>${settings}</dd>` : nothing}
    </dl>`
        : nothing
    }
    ${revisionLinks("Used in", outputs, index.labels)}
  </div>`;
}

export const revisionLabel = ({ revision, number }: RevisionTarget) => `${revision.file_name}, revision ${number}`;

function revisionMap(file: ProjectFile, numbers: Map<string, number>) {
  if (file.revisions.length < 2) return nothing;
  const ends = new Set(tips(file));
  return html`<nav class="projects-project-detail-revision-map" aria-label=${`Revision map for ${file.file_name}`}>
    ${file.revisions.map((revision, index) => {
      const number = index + 1;
      const parent = numbers.get(revision.parent_revision_id ?? "");
      const tip = ends.has(revision);
      const label = [`Revision ${number}`, parent && `from ${parent}`, tip && "tip", revision.pinned && "pinned"]
        .filter(Boolean)
        .join(", ");
      return html`<a class="projects-project-detail-chip" href=${fragmentHref("revision", revision.id)} aria-label=${label} title=${label} data-tip=${tip}>
        ${parent ? html`<small>r${parent} → </small>` : nothing}<strong>r${number}</strong>
        ${tip ? " · Tip" : nothing}${revision.pinned ? " · Pinned" : nothing}
      </a>`;
    })}
  </nav>`;
}

export function fileHistory(
  view: HistoryView,
  file: ProjectFile,
  path: string | undefined,
  latest: boolean,
  assignment: unknown,
) {
  const numbers = new Map(file.revisions.map(({ id }, index) => [id, index + 1]));
  return html`<div class="card projects-project-detail-file">
    ${path ? html`<p class="published-path"><span class="project-label">Published path</span> <bdi>${path}</bdi></p>` : nothing}
    ${revisionMap(file, numbers)}
    ${revisionGroups(file, latest).map(({ session, start, revisions }) => {
      const rows = revisions.map((revision, index) =>
        revisionRow(view, file, { revision, number: start + index }, numbers.get(revision.parent_revision_id ?? "")),
      );
      return session
        ? html`<fieldset class="projects-project-detail-session"><legend>Session from revision ${session}</legend>${rows}</fieldset>`
        : rows;
    })}
    ${assignment}
  </div>`;
}

const retention = { kept: "Kept", protected: "Protected", outside: "Outside policy" };

function retentionPreview(revision: FileRevision) {
  return html`<div class="projects-project-detail-chips">
    ${revision.retention ? html`<span>Retention preview: ${retention[revision.retention]}</span>` : nothing}
    ${revision.pinned ? html`<strong>Pinned</strong>` : nothing}
  </div>`;
}

function revisionRow(view: HistoryView, file: ProjectFile, target: RevisionTarget, parent?: number) {
  const { revision, number } = target;
  const label = revisionLabel(target);
  const imported = revision.id === view.project.revision_id;
  const kind = file.kind[0]?.toUpperCase() + file.kind.slice(1);
  const facts = [kind, revision.origin !== "manual_import" && projectSize(revision.size)].filter(Boolean).join(" · ");
  return html`<fieldset class="projects-project-detail-revision" id=${`revision-${revision.id}`} aria-label=${label} tabindex="-1">
    <div class="projects-project-detail-heading"><div>
      ${imported ? initialHeading(view, revision.origin) : uploadHeading(view, target, parent)}
      <p class="projects-project-detail-meta">${facts} · <time datetime=${revision.saved_at}>${savedDate.format(new Date(revision.saved_at))}</time></p>
      ${retentionPreview(revision)}
      ${!imported ? revisionDetails(file, revision, label) : nothing}
    </div><div class="projects-project-detail-chips">
      ${!imported ? html`<a class="projects-project-detail-chip" href=${download(view, revision.id, "original")} aria-label=${`Download ${label}`} download>Download</a>` : nothing}
      ${view.actions({ revision, number })}
    </div></div>
    ${revisionOrigin(revision, label)}${lineage(revision, view.lineage)}
    ${imported ? initialDownloads(view) : nothing}
  </fieldset>`;
}

function revisionDetails(file: ProjectFile, revision: FileRevision, label: string) {
  return html`<details class="projects-project-detail-meta" aria-label=${`Revision details for ${label}`}>
    <summary aria-label=${`Details for ${label}`}>Details</summary>
    <p>File ID: ${file.id}</p><p>Revision ID: ${revision.id}</p>
    ${revision.origin !== "external" ? html`<p>Saved by profile: ${revision.saved_by}</p>` : nothing}
    ${revision.sha256 ? html`<p>SHA-256: ${revision.sha256}</p>` : nothing}
  </details>`;
}

const origins: Partial<Record<FileRevision["origin"], string>> = {
  revision: "From a saved revision",
  attributed_import: "Imported file",
  own_design: "Imported file",
  local_upload: "Local upload",
};

function revisionSummary(number: number, parent?: number, origin?: FileRevision["origin"]) {
  return [`Revision ${number}`, parent ? `From revision ${parent}` : origin && origins[origin]]
    .filter(Boolean)
    .join(" · ");
}

function fileTitle(view: HistoryView, name: string) {
  return view.lineage
    ? html`<h5 class="projects-project-detail-subtitle">${name}</h5>`
    : html`<h4 class="projects-project-detail-subtitle">${name}</h4>`;
}

function uploadHeading(view: HistoryView, { revision, number }: RevisionTarget, parent?: number) {
  return html`${number === 1 ? fileTitle(view, revision.file_name) : html`<strong>${revision.file_name}</strong>`}
    <p>${revisionSummary(number, parent, revision.origin)}</p>
    ${revision.origin === "external" ? html`<p>External edit</p>` : nothing}
    ${revision.automatic ? html`<p>Captured automatically</p>` : nothing}`;
}

function initialHeading(view: HistoryView, origin?: FileRevision["origin"]) {
  const { project } = view;
  const profile = project.details?.profile_title?.trim();
  const facts = [
    profile && project.file_name,
    revisionSummary(1, undefined, origin),
    !project.original && projectSize(project.details?.file_size),
    projectPlates(project.details?.plate_count),
  ];
  return html`<div>${fileTitle(view, profile || project.file_name)}<p class="projects-project-detail-meta">${facts.filter(Boolean).join(" · ")}</p></div>`;
}

function download(view: HistoryView, revision: string, kind: "original" | "rebuilt") {
  return view.asset(projectDownload({ id: view.project.id, revision_id: revision }, kind));
}

function initialDownloads(view: HistoryView) {
  const { project } = view;
  const description = detailId("rebuilt");
  return html`
    ${originalDownload(view)}
    ${
      isPrintProject(project)
        ? html`<div class="projects-project-detail-download-row projects-project-detail-row">
      <p id=${description}>Rebuilt from saved parts. The file may differ from the import.</p>
      <a class=${project.original ? "projects-project-detail-chip" : "projects-project-detail-action"} href=${download(view, project.revision_id, "rebuilt")}
        aria-describedby=${description} download>Download 3MF</a>
    </div>`
        : nothing
    }`;
}

function originalDownload(view: HistoryView) {
  const { project } = view;
  const { original } = project;
  if (!original) return nothing;
  const label =
    isPrintProject(project) && original.file_name === project.file_name ? "the imported 3MF" : original.file_name;
  const description = `Exact copy of ${label} · ${projectSize(original.size)}`;
  const id = detailId("download");
  return html`<div class="projects-project-detail-download-row projects-project-detail-row">
    <div><p id=${id}>${description}</p>${view.digest(original.sha256)}</div>
    <a class="projects-project-detail-action" href=${download(view, project.revision_id, "original")} aria-describedby=${id} download>Download original</a>
  </div>`;
}

export function importedFile(view: HistoryView) {
  return html`<div class="card projects-project-detail-file">${initialHeading(view)}${initialDownloads(view)}</div>`;
}
