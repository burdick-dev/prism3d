import { type BrowserRuntime, type Mutation, type Resource, ResourceController } from "@prism3d/shared/runtime";
import type { ReactiveController, ReactiveControllerHost } from "lit";
import { notices, type Outcome } from "../../fleet-data/requests";

type Reading = { state: string; unit: string | null };
export type PlugState = "on" | "off";

interface PowerReading {
  readonly printer_id: string;
  readonly revision: string | null;
  readonly plug: Reading | null;
  readonly power: Reading | null;
}

export interface PlugTarget {
  readonly state: PlugState;
  readonly revision: string;
}

interface PowerCommand extends PlugTarget {
  readonly printerId: string;
}

const unconfirmed: Outcome = { ok: false, notice: notices.powerUnconfirmed };

// These endpoints live outside /api/printers/, at the host's existing API base.
const host = { id: "host" };
const powerPath = "home-assistant/power";
const refreshEvery = 10_000;
const polls = new WeakMap<BrowserRuntime, { users: Set<() => void>; timer: ReturnType<typeof setInterval> }>();

function joinPoll(runtime: BrowserRuntime, retry: () => void) {
  let poll = polls.get(runtime);
  if (!poll) {
    const users = new Set<() => void>();
    const timer = setInterval(() => users.values().next().value?.(), refreshEvery);
    poll = { users, timer };
    polls.set(runtime, poll);
  }
  const { users, timer } = poll;
  users.add(retry);
  return () => {
    users.delete(retry);
    if (users.size) return;
    clearInterval(timer);
    polls.delete(runtime);
  };
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function reading(value: unknown): Reading | null {
  if (value == null) return null;
  if (object(value)) {
    const { state, unit } = value;
    if (typeof state === "string" && (unit == null || typeof unit === "string")) return { state, unit: unit ?? null };
  }
  throw new Error("Invalid power reading");
}

function decode(value: unknown): PowerReading[] {
  const rows = object(value) ? value["readings"] : undefined;
  if (!Array.isArray(rows)) throw new Error("Invalid fleet power readings");
  return rows.map((row: unknown) => {
    if (!object(row)) throw new Error("Invalid printer power readings");
    const { printer_id, revision, plug_state, power } = row;
    if (typeof printer_id !== "string" || (revision != null && typeof revision !== "string")) {
      throw new Error("Invalid printer power binding");
    }
    return { printer_id, revision: revision ?? null, plug: reading(plug_state), power: reading(power) };
  });
}

const fleetPower: Resource<PowerReading[]> = {
  owner: host,
  key: ["printer-power"],
  staleTime: refreshEvery,
  async read({ request }) {
    const response = await request(`${powerPath}/readings`);
    if (!response.ok) throw new Error("Power readings unavailable");
    return decode(await response.json());
  },
};

const setPlug: Mutation<PowerCommand, Outcome> = {
  owner: host,
  record: ({ printerId }) => ["printer-power", printerId],
  async write({ printerId, state, revision }, { request }) {
    try {
      const response = await request(`${powerPath}/${encodeURIComponent(printerId)}/switch`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ state, revision }),
      });
      if (response.status === 204) return { ok: true };
      const body: unknown = await response.json();
      if (object(body) && typeof body["error"] === "string") return { ok: false, notice: body["error"] };
    } catch {
      // No acknowledgement: read the outlet again rather than guessing or retrying the command.
    }
    return unconfirmed;
  },
  effects(_outcome, _input, cache) {
    cache.invalidate(fleetPower.key);
  },
};

export function switchPlug(runtime: BrowserRuntime, command: PowerCommand) {
  return runtime.mutate(setPlug, command).catch(() => unconfirmed);
}

export class PowerController implements ReactiveController {
  private readonly reader: ResourceController<PowerReading[]>;
  private runtime: BrowserRuntime | undefined;
  private stopPoll: (() => void) | undefined;

  constructor(element: ReactiveControllerHost) {
    this.reader = new ResourceController(element);
    element.addController(this);
  }

  use(runtime: BrowserRuntime | undefined) {
    if (runtime === this.runtime) return;
    this.hostDisconnected();
    this.runtime = runtime;
    this.reader.use(runtime, fleetPower);
  }

  hostUpdated() {
    // Query Core coalesces all readers of this key. The host API has no stream,
    // so use one timer to ask an active observer to refresh the shared resource.
    if (this.runtime?.apiBase(host.id) && this.runtime.session) {
      this.stopPoll ??= joinPoll(this.runtime, () => this.reader.retry());
    } else {
      this.hostDisconnected();
    }
  }

  hostDisconnected() {
    this.stopPoll?.();
    this.stopPoll = undefined;
  }

  forPrinter(id: string) {
    const value = this.reader.value;
    if (value?.status !== "ready" && value?.status !== "failed") return undefined;
    const source = value.data?.find((row) => row.printer_id === id);
    if (!source) return undefined;
    const { plug, power, revision } = source;
    // Only a successful snapshot can remove a configured role. Stale readings
    // must never be offered as an actionable switch or a current measurement.
    const failed = value.status === "failed";
    const state: PlugState | "unavailable" =
      !failed && (plug?.state === "on" || plug?.state === "off") ? plug.state : "unavailable";
    const target: PlugTarget | undefined = revision && state !== "unavailable" ? { state, revision } : undefined;
    const draw = !failed && (!plug || state === "on") ? measure(power) : null;
    return { plug: plug ? state : null, meter: power !== null, target, draw };
  }
}

function measure(power: Reading | null) {
  const value = power?.state.trim();
  const unit = power?.unit?.trim();
  return value && unit && Number.isFinite(Number(value)) ? `${value} ${unit}` : null;
}

export type PowerView = NonNullable<ReturnType<PowerController["forPrinter"]>>;
