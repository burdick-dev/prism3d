import { type BrowserRuntime, ResourceController } from "@prism3d/shared/runtime";
import type { ReactiveControllerHost } from "lit";
import type { SectionContext } from "../../../../../../shared/web/src/settings";
import {
  type Binding,
  type BindingAction,
  bindingFailure,
  bindingMutation,
  bindingResource,
  climateAdapter,
  type Destination,
  powerAdapter,
} from "./binding-api";
import { outcome } from "./requests";
import { type Device, type Role, rolesFor, type SensorType } from "./sensors";
import { dataOf, failureOf } from "./view";

const climate = climateAdapter(false);
const workshopClimate = climateAdapter(true);

export function installedOwners(settings: SectionContext | undefined) {
  if (settings?.session.access.role !== "admin") return { printers: false, climate: false };
  const { installed, ingressPath, standaloneFilament, climate } = settings;
  return {
    printers: !ingressPath && !standaloneFilament && installed.some(({ id }) => id === "printers"),
    climate: climate && installed.some(({ id }) => id === "filament"),
  };
}

export class SensorStore {
  readonly bindings: ResourceController<Binding[]>;
  readonly destinations: ResourceController<Destination[]>;
  private runtime: BrowserRuntime | undefined;
  private adapter: typeof powerAdapter | undefined;
  private targetsEnabled = false;

  constructor(
    host: ReactiveControllerHost,
    readonly type: SensorType,
  ) {
    this.bindings = new ResourceController(host);
    this.destinations = new ResourceController(host);
  }

  use(runtime: BrowserRuntime | undefined, printers: boolean, configured: boolean) {
    const adapter = adapterFor(this.type, printers);
    const changed = this.syncBindings(runtime, adapter);
    const enabled = !!runtime && (configured || this.hasBindings);
    if (changed || enabled !== this.targetsEnabled) {
      this.targetsEnabled = enabled;
      this.destinations.use(runtime, enabled ? adapter.destinations : undefined);
    }
  }

  private syncBindings(runtime: BrowserRuntime | undefined, adapter: typeof powerAdapter) {
    if (runtime === this.runtime && adapter === this.adapter) return false;
    this.runtime = runtime;
    this.adapter = adapter;
    this.bindings.use(runtime, bindingResource(this.type, adapter));
    return true;
  }

  get hasBindings() {
    return !!dataOf(this.bindings.value)?.length;
  }

  get current() {
    return dataOf(this.bindings.value);
  }

  get targets() {
    return dataOf(this.destinations.value);
  }

  get failed() {
    return failureOf(this.bindings.value)
      ? this.bindings
      : failureOf(this.destinations.value)
        ? this.destinations
        : null;
  }

  async write(action: BindingAction) {
    const { runtime, adapter, type } = this;
    const fallback = bindingFailure(action);
    if (!runtime || !adapter) return outcome<null>(() => Promise.reject(new Error(fallback)), fallback);
    const result = await outcome(() => runtime.mutate(bindingMutation(type, adapter), action), fallback);
    return result.ok ? result.data : result;
  }
}

function adapterFor(type: SensorType, printers: boolean) {
  if (type === "power") return powerAdapter;
  return printers ? workshopClimate : climate;
}

export type SavedSensor = { type: SensorType; binding: Binding; destination: string };
type Target = Destination & { linked: boolean; roles: Role[] };

/** A printer has one link. A place can take another device, but never the same role twice. */
export function targetOptions(store: SensorStore, device: Device, edit?: Binding): Target[] {
  const { current, targets, type } = store;
  if (!current || !targets) return [];
  const others = current.filter((binding) => binding.revision !== edit?.revision);
  const compatible = rolesFor(device, type).filter(({ entities, kind }) => entities.length || edit?.entities[kind]);
  const options: Target[] = [];
  for (const item of targets) {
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
