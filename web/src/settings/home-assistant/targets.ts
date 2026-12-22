import type { Binding, Destination } from "./binding-api";
import { type Device, type Role, rolesFor, type SensorType } from "./sensors";
import type { BindingStore } from "./use-bindings";

type Target = Destination & { linked: boolean; roles: Role[] };

/** A printer has one link. A place can take another device, but never the same role twice. */
export function targetOptions(
  { bindings, destinations }: BindingStore,
  type: SensorType,
  device: Device,
  edit?: Binding,
): Target[] {
  if (!bindings.result?.ok || !destinations.result?.ok) return [];
  const others = bindings.result.data.filter((binding) => !edit || binding.revision !== edit.revision);
  const compatible = rolesFor(device, type).filter(({ entities, kind }) => entities.length || edit?.entities[kind]);
  const options: Target[] = [];
  for (const item of destinations.result.data) {
    const kinds = compatible.map(({ kind }) => kind).filter((role) => validRole(type, item, role));
    if (!kinds.length) continue;
    const existing = others.filter((binding) => binding.target === item.id);
    const roles = kinds.filter((role) => !existing.some(({ entities }) => entities[role]));
    const linked = !roles.length || existing.some((binding) => type === "power" || binding.deviceId === device.id);
    options.push({ ...item, linked, roles });
  }
  return options;
}

function validRole(type: SensorType, target: Destination, role: Role) {
  return type === "power" || target.kind === "dryer" || role === "humidity" || role === "temperature";
}
