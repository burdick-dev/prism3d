import { type ReactNode, useId } from "react";
import { Button, Select } from "../../ui";
import type { EntityChoices as Choices } from "./binding-api";
import { type Device, type Entity, type Role, reading, type rolesFor } from "./sensors";

export function EntityChoices({
  device,
  roles,
  children,
  choices,
  busy,
  onChoose,
  onBack,
}: {
  device: Device;
  roles: ReturnType<typeof rolesFor>;
  children: ReactNode;
  choices: Choices;
  busy: boolean;
  onChoose: (role: Role, id: string) => void;
  onBack?: (() => void) | undefined;
}) {
  const count = roles.reduce((total, role) => total + role.entities.length, 0);
  return (
    <>
      <div className="ha-picked-device">
        <div className="ha-row">
          <span>{device.name}</span>
          {onBack ? (
            <Button type="button" variant="secondary" disabled={busy} onClick={onBack}>
              Change device
            </Button>
          ) : null}
        </div>
        <p className="hint">
          {[device.area, `${count} compatible ${count === 1 ? "entity" : "entities"}`].filter(Boolean).join(" · ")}
        </p>
      </div>
      {children}
      {roles.map(({ kind, label, entities }) => (
        <RoleChoice
          key={kind}
          kind={kind}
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
  kind,
  label,
  entities,
  id,
  busy,
  onChoose,
}: {
  kind: Role;
  label: string;
  entities: Entity[];
  id: string;
  busy: boolean;
  onChoose: (id: string) => void;
}) {
  const hintId = useId();
  const selected = entities.find((entity) => entity.id === id);
  const controlsPlug = kind === "plug_state" && entities.length > 0;
  if (!entities.length && !id) return <p className="hint">No {label.toLowerCase()} entities on this device.</p>;
  return (
    <div className="field">
      <Select
        label={`${label} · optional`}
        aria-describedby={controlsPlug ? hintId : undefined}
        value={id}
        disabled={busy}
        onChange={(event) => onChoose(event.target.value)}
      >
        <option value="">None</option>
        {id && !selected ? (
          <option value={id} disabled>
            Unavailable: {id}
          </option>
        ) : null}
        {entities.map((entity) => (
          <option key={entity.id} value={entity.id}>
            {entity.name} · {reading(entity)}
          </option>
        ))}
      </Select>
      {controlsPlug ? (
        <p id={hintId} className="hint">
          Assigning a plug switch enables manual on/off from the printer card.
        </p>
      ) : null}
      {selected ? <output className="ha-reading">{reading(selected)}</output> : null}
    </div>
  );
}
