import { Button, Field, Select } from "../../ui";
import { type ProjectHistory, revisionChoices } from "../data/file-api";
import { extension } from "../data/import-file";
import { type Credit, designation, type Entry, member } from "../data/import-review";
import type { IntakeTarget } from "../data/intake";
import { projectSize } from "../data/project-presentation";

type RowProps = {
  item: Entry;
  label: string;
  target: IntakeTarget;
  initial: boolean;
  history?: ProjectHistory | undefined;
  invalid: boolean;
  change: (item: Entry) => void;
  remove: () => void;
};

function choices(item: Entry, history?: ProjectHistory) {
  const options: { label: string; target: IntakeTarget }[] = [{ label: "Project files", target: { type: "project" } }];
  if (!history) {
    options.unshift({ label: "First model", target: { type: "initial_model" } });
    return options;
  }
  history.models?.forEach((model) => {
    options.push({ label: `Model · ${model.name}`, target: { type: "model", model_id: model.id } });
  });
  const compatible = new Set(
    history.files.flatMap(({ revisions }) =>
      revisions.filter((rev) => extension(rev.file_name) === extension(item.name)).map((rev) => rev.id),
    ),
  );
  for (const revision of revisionChoices(history)) {
    if (!compatible.has(revision.id)) continue;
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

function Placement({ item, history, target, change }: RowProps) {
  const options = choices(item, history);
  return (
    <Select
      label="Placement"
      value={key(target)}
      onChange={(event) => {
        const option = options[event.currentTarget.selectedIndex];
        if (option) change({ ...item, target: option.target });
      }}
    >
      {options.map((option) => (
        <option key={key(option.target)} value={key(option.target)}>
          {option.label}
        </option>
      ))}
    </Select>
  );
}

const fields: [keyof Credit, string][] = [
  ["creator", "Creator"],
  ["profile_author", "Profile author"],
  ["source_url", "Original listing URL"],
  ["license", "License"],
  ["license_url", "License URL"],
];

function CreditEditor({ item, invalid, change }: RowProps) {
  return (
    <details className="intake-credit">
      <summary>Edit details</summary>
      <p>Optional credit for this file. Library keeps embedded details separately.</p>
      {fields.map(([name, label]) => (
        <Field
          key={name}
          label={label}
          type={name.endsWith("url") ? "url" : "text"}
          value={item.credit[name] ?? ""}
          onChange={(event) => change({ ...item, credit: { ...item.credit, [name]: event.currentTarget.value } })}
          aria-invalid={invalid || undefined}
        />
      ))}
    </details>
  );
}

function action({ item, initial, target }: RowProps) {
  if (initial) return "First model · Initial file";
  if (target.type === "revision") return "Update a revision";
  return extension(item.name) === ".3mf" ? "Separate print profile" : "New file";
}

function creditSummary(details: Credit) {
  const credit = Object.values(details)
    .map((value) => value.trim())
    .filter(Boolean);
  return credit.length ? `Credit to save: ${credit.join(" · ")}` : "Credit unknown";
}

export function ReviewRow(props: RowProps) {
  const { item, label, initial, invalid, remove } = props;
  return (
    <fieldset className="intake-row" aria-label={label}>
      <div className="intake-row-heading">
        <div>
          <p className="project-label">{action(props)}</p>
          <strong>{label}</strong>
          <p>
            {designation(item)} · {projectSize(item.size)}
          </p>
        </div>
        <Button type="button" variant="secondary" onClick={remove}>
          {member(item) ? "Remove ZIP" : "Remove"}
        </Button>
      </div>
      {!initial && <Placement {...props} />}
      <p>{creditSummary(item.credit)}</p>
      <CreditEditor {...props} />
      {invalid && (
        <p className="banner" role="alert">
          Use HTTP or HTTPS links without credentials and keep each detail within 4,096 bytes.
        </p>
      )}
    </fieldset>
  );
}
