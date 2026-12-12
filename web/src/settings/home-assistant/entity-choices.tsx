import { Button, Select } from "../../ui";
import type { EntityChoices as Choices } from "./binding-api";
import { type Device, type Entity, type Role, reading, rolesFor, type SensorType } from "./sensors";

export function EntityChoices({
  device,
  type,
  choices,
  busy,
  onChoose,
  onBack,
}: {
  device: Device;
  type: SensorType;
  choices: Choices;
  busy: boolean;
  onChoose: (role: Role, id: string) => void;
  onBack: () => void;
}) {
  const roles = rolesFor(device, type);
  const count = roles.reduce((total, role) => total + role.entities.length, 0);
  return (
    <>
      <div className="ha-picked-device">
        <div className="ha-row">
          <span>{device.name}</span>
          <Button type="button" variant="secondary" disabled={busy} onClick={onBack}>
            Change device
          </Button>
        </div>
        <p className="hint">
          {[device.area, `${count} compatible ${count === 1 ? "entity" : "entities"}`].filter(Boolean).join(" · ")}
        </p>
      </div>
      {roles.map(({ kind, label, entities }) => (
        <RoleChoice
          key={kind}
          label={label}
          entities={entities}
          id={choices[kind] ?? ""}
          busy={busy}
          onChoose={(id) => onChoose(kind, id)}
        />
      ))}
    </>
  );
}

function RoleChoice({
  label,
  entities,
  id,
  busy,
  onChoose,
}: {
  label: string;
  entities: Entity[];
  id: string;
  busy: boolean;
  onChoose: (id: string) => void;
}) {
  const selected = entities.find((entity) => entity.id === id);
  if (!entities.length) return <p className="hint">No {label.toLowerCase()} entities on this device.</p>;
  return (
    <div className="field">
      <Select
        label={`${label} · optional`}
        value={id}
        disabled={busy}
        onChange={(event) => onChoose(event.target.value)}
      >
        <option value="">None</option>
        {entities.map((entity) => (
          <option key={entity.id} value={entity.id}>
            {entity.name} · {reading(entity)}
          </option>
        ))}
      </Select>
      {selected ? <output className="ha-reading">{reading(selected)}</output> : null}
    </div>
  );
}
