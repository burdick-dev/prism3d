import { Field, Select } from "../../../../ui";
import { captures, displays, hasChoice, limits, type Policy, retentions, validNumber } from "./data";

type Props = { policy: Policy; edit: (next: Policy) => void; disabled: boolean };

function options(labels: Record<string, string>) {
  return Object.entries(labels).map(([value, label]) => (
    <option key={value} value={value}>
      {label}
    </option>
  ));
}

function timing({ capture, presentation }: Policy) {
  const uses = [];
  if (capture === "session") uses.push("quiet period after the last edit");
  if (capture === "scheduled") uses.push("interval since the last revision");
  if (presentation === "sessions") uses.push("gap between history sessions");
  return uses.join(" and ");
}

function needsAmount(retention: Policy["retention"]) {
  return retention === "days" || retention === "last";
}

function numberField(name: keyof typeof limits, value: number, change: (update: Partial<Policy>) => void) {
  return {
    type: "number",
    min: 1,
    max: limits[name],
    required: true,
    "aria-invalid": !validNumber(name, value),
    value: Number.isNaN(value) ? "" : value,
    onChange: (event: React.ChangeEvent<HTMLInputElement>) => change({ [name]: event.currentTarget.valueAsNumber }),
  };
}

// Both numbers are required on the wire, even after hiding an unfinished field.
function hiddenDefault(name: keyof typeof limits, value: number, visible: boolean) {
  if (visible || validNumber(name, value)) return value;
  return name === "minutes" ? 30 : 10;
}

export function PolicyFields({ policy, edit, disabled }: Props) {
  const { capture, retention, presentation, minutes, amount } = policy;
  const time = timing(policy);
  function change(update: Partial<Policy>) {
    const next = { ...policy, ...update };
    next.minutes = hiddenDefault("minutes", next.minutes, !!timing(next));
    next.amount = hiddenDefault("amount", next.amount, needsAmount(next.retention));
    edit(next);
  }
  return (
    <>
      <fieldset className="policy-fields" disabled={disabled}>
        <Select
          label="Capture"
          value={capture}
          onChange={(event) => {
            const value = event.currentTarget.value;
            if (hasChoice(captures, value)) change({ capture: value });
          }}
        >
          {options(captures)}
        </Select>
        <Select
          label="History display"
          value={presentation}
          onChange={(event) => {
            const value = event.currentTarget.value;
            if (hasChoice(displays, value)) change({ presentation: value });
          }}
        >
          {options(displays)}
        </Select>
        {time && <Field label="Minutes" hint={`Sets the ${time}.`} {...numberField("minutes", minutes, change)} />}
      </fieldset>
      <p>
        With automatic capture, Projects scans every minute while a writer has a project in view. Only settled edits to
        tracked files can be saved. Edits overwritten between scans can’t be recovered. Grouped history starts a new
        session after a branch or an idle gap.
      </p>
      <fieldset className="policy-fields" disabled={disabled}>
        <Select
          label="Retention"
          value={retention}
          onChange={(event) => {
            const value = event.currentTarget.value;
            if (hasChoice(retentions, value)) change({ retention: value });
          }}
        >
          {options(retentions)}
        </Select>
        {needsAmount(retention) && (
          <Field
            label="Amount"
            hint={retention === "days" ? "Number of days." : "Number of revisions."}
            {...numberField("amount", amount, change)}
          />
        )}
      </fieldset>
      <RetentionHint retention={retention} />
    </>
  );
}

function RetentionHint({ retention }: Pick<Policy, "retention">) {
  return (
    <p>
      {retention === "progressive" &&
        "Keep all revisions for 24 hours, then the last per UTC day for 30 days, then the last per UTC month. "}
      Retention is a preview only. Nothing is deleted. Pin a revision to protect it.
    </p>
  );
}
