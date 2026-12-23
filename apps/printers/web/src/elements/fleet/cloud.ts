import type { BrowserRuntime, Mutation, Resource } from "@prism3d/shared/runtime";
import type { FleetPrinter } from "../../fleet-data/fleet-printer";
import { type PrusaPrinter, prusaFleetResource } from "../../fleet-data/prusa-fleet";

type Demand = Pick<PrusaPrinter, "account_id" | "revision">;

function demandFor(fleet: readonly FleetPrinter[], personal: readonly PrusaPrinter[]) {
  const demands = new Map<string, Demand>();
  function add({ account_id, revision }: Demand) {
    const binding = { account_id, revision };
    demands.set(JSON.stringify(binding), binding);
  }
  for (const printer of fleet) if ("snapshot" in printer) add(printer.snapshot);
  for (const printer of personal) if (printer.local_id && printer.supplement_due === true) add(printer);
  return demands;
}

const poll: Mutation<Demand, number> = {
  owner: prusaFleetResource.owner,
  record: ({ account_id }) => ["prusa-account", account_id],
  async write(demand, { request }) {
    const response = await request("prusa-connect/poll", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      redirect: "error",
      body: JSON.stringify(demand),
    });
    return response.status;
  },
};

export function cloudForVisit(visit: number): Resource<PrusaPrinter[] | null> {
  return { ...prusaFleetResource, key: [...prusaFleetResource.key, visit] };
}

export function readingExpiry(at: number, update: () => void) {
  return Number.isFinite(at) ? setTimeout(update, Math.max(0, at - Date.now())) : undefined;
}

/** One provider demand per currently visible account, never per card. */
export class CloudDemand {
  private generation = 0;
  private demand = "";
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly refresh: (failed: boolean, denied: boolean) => void,
    private readonly page: Document,
  ) {}

  use(runtime: BrowserRuntime, fleet: readonly FleetPrinter[], personal: readonly PrusaPrinter[]) {
    const demands = demandFor(fleet, personal);
    const key = [...demands.keys()].sort().join("\n");
    if (this.demand === key) return;
    this.stop();
    this.demand = key;
    if (!key) return;
    const generation = this.generation;
    const check = async () => {
      if (this.page.hidden || generation !== this.generation) return;
      const statuses = await Promise.all(
        [...demands.values()].map((target) => runtime.mutate(poll, target).catch(() => 0)),
      );
      if (generation !== this.generation) return;
      const denied = statuses.some((status) => status === 401 || status === 403 || status === 409);
      this.refresh(!denied && statuses.some((status) => status !== 204), denied);
      if (!denied) this.timer = setTimeout(() => void check(), 10_000);
    };
    this.timer = setTimeout(() => void check(), 1_000);
  }

  stop() {
    this.generation += 1;
    this.demand = "";
    clearTimeout(this.timer);
  }
}
