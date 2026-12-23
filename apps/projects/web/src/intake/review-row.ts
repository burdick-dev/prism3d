import { html, nothing } from "lit";
import { type ProjectHistory, revisionChoices } from "../project-files/file-api";
import { fileCount, projectSize } from "../screen/project-presentation";
import { extension } from "./file-problems";
import type { IntakeTarget } from "./placements";
import { type Credit, designation, type Entry, member } from "./review-plan";
import { alert, button, field, intakeClass, select } from "./ui";

interface Row {
  readonly item: Entry;
  readonly label: string;
  readonly target: IntakeTarget;
  readonly initial: boolean;
  readonly history?: ProjectHistory | undefined;
  readonly invalid: boolean;
  readonly creditOpen: boolean;
  readonly toggleCredit: () => void;
  readonly change: (item: Entry) => void;
  readonly remove: () => void;
}

function choices(item: Entry, history?: ProjectHistory) {
  const options: { label: string; target: IntakeTarget }[] = [{ label: "Project files", target: { type: "project" } }];
  if (!history) return [{ label: "First model", target: { type: "initial_model" } satisfies IntakeTarget }, ...options];
  for (const model of history.models ?? [])
    options.push({ label: `Model · ${model.name}`, target: { type: "model", model_id: model.id } });
  const compatible = new Set(
    history.files.flatMap(({ revisions }) =>
      revisions.filter((revision) => extension(revision.file_name) === extension(item.name)).map(({ id }) => id),
    ),
  );
  for (const revision of revisionChoices(history)) {
    if (compatible.has(revision.id))
      options.push({
        label: `Update · ${revision.label}`,
        target: { type: "revision", parent_revision_id: revision.id },
      });
  }
  return options;
}

function key(target: IntakeTarget) {
  if (target.type === "revision") return `revision:${target.parent_revision_id}`;
  if (target.type === "model") return `model:${target.model_id}`;
  return target.type;
}

function placement({ item, history, target, change }: Row) {
  const options = choices(item, history);
  const known = options.some((option) => key(option.target) === key(target));
  const entries = options.map(({ label, target }) => ({ label, id: key(target) }));
  if (!known) entries.unshift({ label: "Choose a placement", id: key(target) });
  return select(
    "Placement",
    key(target),
    (id) => {
      const option = options.find(({ target }) => key(target) === id);
      if (option) change({ ...item, target: option.target });
    },
    entries,
  );
}

const credits: readonly [keyof Credit, string][] = [
  ["creator", "Creator"],
  ["profile_author", "Profile author"],
  ["source_url", "Original listing URL"],
  ["license", "License"],
  ["license_url", "License URL"],
];

function creditEditor({ item, invalid, change, creditOpen, toggleCredit }: Row) {
  return html`<details class=${intakeClass("credit")} ?open=${creditOpen}>
    <summary @click=${(event: Event) => {
      event.preventDefault();
      toggleCredit();
    }}>Edit details</summary>
    <p>Optional credit for this file. Library keeps embedded details separately.</p>
    ${credits.map(([name, label]) =>
      field(
        label,
        item.credit[name] ?? "",
        (value) => {
          change({ ...item, credit: { ...item.credit, [name]: value } });
        },
        { type: name.endsWith("_url") ? "url" : "text", invalid },
      ),
    )}
  </details>`;
}

function action({ item, initial, target }: Row) {
  if (initial) return "First model · Initial file";
  if (target.type === "revision") return "Update a revision";
  return extension(item.name) === ".3mf" ? "Separate print profile" : "New file";
}

function creditSummary(credit: Credit) {
  const details = credits
    .map(([name, label]) => {
      const value = credit[name]?.trim();
      return value && `${label} (supplied): ${value}`;
    })
    .filter(Boolean);
  return details.length ? details.join(" · ") : "Credit unknown";
}

export function reviewRow(row: Row) {
  const { item, label, initial, invalid, remove } = row;
  return html`<fieldset class=${intakeClass("row")} aria-label=${label}>
    <div class=${intakeClass("row-heading")}>
      <div><p class=${intakeClass("label")}>${action(row)}</p><strong>${label}</strong>
      <p>${designation(item)} · ${projectSize(item.size)}</p></div>
      ${button(member(item) ? "Remove ZIP" : "Remove", remove, { secondary: true })}
    </div>
    ${initial ? nothing : placement(row)}
    <p>${creditSummary(item.credit)}</p>
    ${creditEditor(row)}
    ${invalid ? alert("invalid_credit", "Use HTTP or HTTPS links without credentials and keep each detail within 4,096 bytes.") : nothing}
  </fieldset>`;
}

export function selectionSummary(entries: readonly Entry[]) {
  const total = entries.reduce((sum, item) => sum + item.size, 0);
  const zip = entries.find(member);
  const inbox = entries.map(({ source }) => source).find((source) => "kind" in source);
  const duplicate = new Set(entries.map((item) => item.name.toLowerCase())).size !== entries.length;
  return html`<p class=${intakeClass("label")}>Selected files</p>
    <h3>${fileCount(entries.length)} · ${projectSize(total)}</h3>
    ${zip ? html`<p>All files from ${zip.source.file.name} stay together. Remove the ZIP to change its contents.</p>` : nothing}
    ${inbox ? html`<p>${inbox.file.name} is already on the server in ${inbox.inbox}. The original stays there.</p>` : nothing}
    ${duplicate ? html`<p role="status">Duplicate names stay separate. Check each placement before saving.</p>` : nothing}`;
}
