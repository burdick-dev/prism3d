import { html, type LitElement, nothing } from "lit";
import {
  type Catalog,
  catalog,
  duplicateNames,
  type Entry,
  emptyFilters,
  type Filters,
  filterFiles,
  groups,
  publishedPaths,
} from "../../project-files/catalog";
import type { ProjectFile, ProjectModel } from "../../project-files/file-api";
import { projectSize } from "../../screen/project-presentation";
import { clearFragment, type Fragment, revisionFile } from "./fragments";
import { detailId, fieldValue } from "./ui";

export class FileBrowser {
  private filters = emptyFilters;
  private selected: { id: string; latest: boolean } | undefined;
  private folders = false;
  private readonly collapsed = new Set<string>();

  constructor(
    private readonly host: LitElement,
    private readonly focusHistory: () => void,
  ) {}

  reset() {
    this.filters = emptyFilters;
    this.selected = undefined;
    this.folders = false;
    this.collapsed.clear();
  }

  reveal(fragment: Fragment, files: readonly ProjectFile[]) {
    this.filters = emptyFilters;
    const file = fragment.kind === "revision" ? revisionFile(files, fragment.id) : undefined;
    this.selected = file ? { id: file.id, latest: false } : undefined;
    this.host.requestUpdate();
  }

  render(
    props: Catalog,
    renderGroup: (
      model: ProjectModel | undefined,
      files: ProjectFile[],
      paths: Map<string, string> | undefined,
      latest: boolean,
    ) => unknown,
  ) {
    const paths = publishedPaths(props);
    const entries = catalog(props, paths);
    const matches = filterFiles(entries, this.filters);
    const selected = this.selected;
    const choice = matches.find(({ file }) => file.id === selected?.id);
    const visible = choice ? [choice.file] : matches.map(({ file }) => file);
    const latest = !!choice && selected?.latest === true;
    const folders = !!paths && this.folders;
    return html`
      ${summary(props.files, props.models)}
      <div class="projects-project-detail-browser-layout">
        ${this.index(entries, matches, folders, !!paths, choice)}
        <div class="projects-project-detail-history" data-detail-history tabindex="-1">
          ${choice ? this.selection(choice, latest) : nothing}
          ${modelGroups(props, visible).map(({ model, files }) => renderGroup(model, files, paths, latest))}
        </div>
      </div>`;
  }

  private index(entries: Entry[], matches: Entry[], folders: boolean, canGroup: boolean, choice?: Entry) {
    return html`<nav class="projects-project-detail-browser" aria-label="File browser">
      <div class="projects-project-detail-toolbar">
        <div class="projects-project-detail-heading"><strong>File browser</strong>
          <button type="button" class="projects-project-detail-chip" @click=${() => this.filter(emptyFilters)}>All files</button>
        </div>
        ${this.controls(entries)}
        ${canGroup ? this.groupSwitch(folders) : nothing}
      </div>
      <div class="projects-project-detail-index">
        ${groups(matches, folders).map(([key, group]) => this.fileGroup(`${folders}:${key}`, group, folders, choice))}
        ${!matches.length ? html`<p role="status">No matching files</p>` : nothing}
      </div>
      ${
        Object.values(this.filters).some(Boolean)
          ? html`<div class="projects-project-detail-chips">
        <span role="status">${matches.length} of ${entries.length} files</span>
        <button type="button" class="projects-project-detail-chip" @click=${() => this.filter(emptyFilters)}>Clear filters</button>
      </div>`
          : nothing
      }
    </nav>`;
  }

  private controls(entries: Entry[]) {
    const { query, pinned, branched, kind } = this.filters;
    const kinds = [...new Set(entries.map(({ file }) => file.kind))].sort();
    return html`
      <input class="projects-project-detail-input" type="search" aria-label="Find files" placeholder="Find files, models or paths" .value=${query}
        @input=${(event: Event) => this.filter({ query: fieldValue(event) })}>
      <div class="projects-project-detail-browser-filters">
        <button type="button" class="projects-project-detail-chip" aria-pressed=${pinned} @click=${() => this.filter({ pinned: !pinned })}>Pinned</button>
        <button type="button" class="projects-project-detail-chip" aria-pressed=${branched} @click=${() => this.filter({ branched: !branched })}>Branched</button>
        <details><summary>${kind || "Type"}</summary><div class="browser-kinds">
          ${kinds.map(
            (value) => html`<button type="button" class="projects-project-detail-chip" aria-pressed=${kind === value}
            @click=${() => this.filter({ kind: kind === value ? "" : value })}>${value}</button>`,
          )}
        </div></details>
      </div>`;
  }

  private groupSwitch(folders: boolean) {
    return html`<fieldset aria-label="Group files by" class="projects-project-detail-browser-mode">
      <button type="button" class="projects-project-detail-chip" aria-pressed=${!folders} @click=${() => this.changeGrouping(false)}>Models</button>
      <button type="button" class="projects-project-detail-chip" aria-pressed=${folders} @click=${() => this.changeGrouping(true)}>Folders</button>
    </fieldset>`;
  }

  private changeGrouping(folders: boolean) {
    this.folders = folders;
    this.host.requestUpdate();
  }

  private fileGroup(key: string, group: { label: string; entries: Entry[] }, folders: boolean, choice?: Entry) {
    const collapsed = this.collapsed.has(key);
    const names = group.entries.map((entry) => ({
      entry,
      name: folders && entry.path ? (entry.path.split("/").at(-1) ?? entry.name) : entry.name,
    }));
    const duplicates = duplicateNames(names.map(({ name }) => name));
    return html`<fieldset class="projects-project-detail-browser-group" aria-label=${group.label}>
      <button type="button" class="projects-project-detail-group-toggle" aria-expanded=${!collapsed} @click=${() => this.toggle(key)}>
        <span aria-hidden="true">${collapsed ? "▸" : "▾"}</span><span>${group.label}</span><span aria-hidden="true">${names.length}</span>
      </button>
      ${
        !collapsed
          ? names.map(({ entry, name }) =>
              this.fileButton(entry, name, choice?.file.id === entry.file.id, duplicates.has(name)),
            )
          : nothing
      }
    </fieldset>`;
  }

  private fileButton(entry: Entry, name: string, selected: boolean, duplicate: boolean) {
    const { file } = entry;
    const facts = [file.kind, `r${file.revisions.length}`, entry.pinned && "pinned", entry.branched && "branched"];
    return html`<button type="button" class="projects-project-detail-browser-entry" aria-pressed=${selected} @click=${() => this.select(file.id)}>
      <span class="browser-icon" aria-hidden="true"><svg width="17" height="20" viewBox="0 0 17 20" fill="none"
        stroke="currentColor" stroke-linejoin="round"><path d="M2 1h8l5 5v13H2zM10 1v5h5M5 10h7m-7 4h5"></path></svg></span>
      <span><strong>${name}</strong><small class="projects-project-detail-browser-facts">${facts.filter(Boolean).join(" · ")}</small>
        ${duplicate ? html`<small class="projects-project-detail-browser-facts">${entry.path ?? file.id}</small>` : nothing}</span>
    </button>`;
  }

  private toggle(key: string) {
    if (!this.collapsed.delete(key)) this.collapsed.add(key);
    this.host.requestUpdate();
  }

  private filter(update: Partial<Filters>) {
    clearFragment(this.host.ownerDocument, "model", "revision");
    this.selected = undefined;
    this.filters = { ...this.filters, ...update };
    this.host.requestUpdate();
  }

  private select(id: string) {
    clearFragment(this.host.ownerDocument, "model", "revision");
    this.selected = { id, latest: true };
    this.focusHistory();
    this.host.requestUpdate();
  }

  private selection(choice: Entry, latest: boolean) {
    const count = choice.file.revisions.length;
    return html`<div class="projects-project-detail-heading">
      <strong>${choice.name}</strong>
      <div class="projects-project-detail-chips">
        ${
          count > 1 && latest
            ? html`<button type="button" class="projects-project-detail-chip" @click=${() => {
                this.selected = { id: choice.file.id, latest: false };
                this.host.requestUpdate();
              }}>Show all ${count} revisions</button>`
            : nothing
        }
        <button type="button" class="projects-project-detail-chip" @click=${() => this.filter(emptyFilters)}>Show all files</button>
      </div>
    </div>`;
  }
}

function modelGroups({ project, files, models }: Catalog, visible: ProjectFile[]) {
  const byId = new Map(models.map((model) => [model.id, { model, files: [] as ProjectFile[] }]));
  const unassigned = { model: undefined, files: [] as ProjectFile[] };
  for (const file of visible) (byId.get(file.model_id ?? "") ?? unassigned).files.push(file);
  const groups = [...byId.values(), unassigned].filter(
    (group) => group.files.length || (group.model && visible.length === files.length),
  );
  const first = groups.find((group) => group.files.some((file) => file.revisions[0]?.id === project.revision_id));
  return first ? [first, ...groups.filter((group) => group !== first)] : groups;
}

function summary(files: ProjectFile[], models: ProjectModel[]) {
  const revisions = files.reduce((sum, file) => sum + file.revisions.length, 0);
  const sizes = files.map((file) => file.revisions.at(-1)?.size);
  const total = sizes.every((size) => typeof size === "number") ? sizes.reduce((a, b) => a + b, 0) : undefined;
  return html`<div class="projects-project-detail-summary">
    <span>${models.length} ${models.length === 1 ? "model" : "models"}</span>
    <span>${revisions} ${revisions === 1 ? "revision" : "revisions"}</span>
    ${total !== undefined ? html`<span>Latest files: <strong>${projectSize(total)}</strong></span>` : nothing}
  </div>`;
}

export function groupSection(model: ProjectModel | undefined, edit: unknown, files: ProjectFile[], rows: unknown) {
  const title = detailId("model");
  return html`<section class="projects-project-detail-model" aria-labelledby=${title} tabindex="-1" id=${model ? `model-${model.id}` : nothing}>
    ${
      model
        ? html`<header class="projects-project-detail-chips"><span>Model</span>
        <h4 class="projects-project-detail-subtitle" id=${title}>${model.name}</h4>${edit}</header>`
        : html`<h4 class="projects-project-detail-subtitle" id=${title}>Project files</h4>`
    }
    ${files.length ? rows : html`<p class="projects-project-detail-meta">No files yet.</p>`}
  </section>`;
}
