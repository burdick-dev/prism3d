import { eventStream } from "./event-stream";

const spoolCode = "K7Q2M";
const printerId = "fixture-printer";
const collection = "/api/filament/spools";
const stock = `${collection}/${spoolCode}`;
const printers = "/api/printers";

// Just enough private HTTP for the real contributions to reach the publication assertions.
const settingsReads: Readonly<Record<string, object>> = {
  "/api/filament/clients": { clients: [] },
  "/api/printers/display-preference": { default_view: "cards", profile_scope: "contract-profile" },
  "/api/projects/discover/settings": { providers: [], communities: [], credentials_available: false },
  "/api/projects/community-accounts/myminifactory": {
    enabled: true,
    status: "not_connected",
    checked_at: null,
    revision: "contract-revision",
  },
};

type Spool = {
  code: string;
  color: { name: string };
  starting_grams: number;
  remaining_grams: number;
  archived_at: null;
};
function printerRecord(name: string, address: string) {
  return {
    id: printerId,
    name,
    address,
    model: { id: "snapmaker-u1", name: "Snapmaker U1", description: "", protocol: "moonraker", drawing: "toolchanger" },
    status: "unavailable",
    job_state: null,
    job_name: null,
    job_progress: null,
    nozzle_temp: null,
    bed_temp: null,
    chamber_temp: null,
    print_duration: null,
    remaining_seconds: null,
    light_on: null,
    slots: null,
    toolheads: [],
    has_token: true,
  };
}

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

// Minimal test-only HTTP service. It does not implement admission, storage, or printer protocols.
export function networkFixture() {
  let spool: Spool | undefined;
  let printer: ReturnType<typeof printerRecord> | undefined;
  const notices = eventStream();
  const observations = eventStream();

  function read(path: string) {
    if (path === printers) return Response.json(printer ? [printer] : []);
    if (path === "/api/printers/events") return observations.response();
    if (path === "/api/filament/events") return notices.response();
    if (path === stock && spool) return Response.json(spool);
    const settings = settingsReads[path];
    if (settings) return Response.json(settings);
    return new Response(null, { status: 404 });
  }

  function addSpool({ remaining_weight_grams, starting_weight_grams, custom }: Record<string, unknown>) {
    const color = record(custom) && record(custom["values"]) ? custom["values"]["color.name"] : undefined;
    if (
      typeof color !== "string" ||
      typeof starting_weight_grams !== "number" ||
      typeof remaining_weight_grams !== "number"
    ) {
      return new Response(null, { status: 400 });
    }
    spool = {
      code: spoolCode,
      color: { name: color },
      starting_grams: starting_weight_grams,
      remaining_grams: remaining_weight_grams,
      archived_at: null,
    };
    return Response.json({ spools: [spool] }, { status: 201 });
  }

  function weigh(grams: unknown) {
    if (!spool) return new Response(null, { status: 404 });
    if (typeof grams !== "number") return new Response(null, { status: 400 });
    spool.remaining_grams = grams;
    notices.publish("spools", { ids: [spoolCode] });
    return Response.json(spool);
  }

  return async (request: Request, path: string) => {
    if (request.method === "GET") return read(path);
    if (request.method !== "POST") return new Response(null, { status: 405 });
    const body: unknown = await request.json();
    if (!record(body)) return new Response(null, { status: 400 });
    if (path === collection) return addSpool(body);
    if (path === `${stock}/weight`) return weigh(body["remaining_grams"]);
    if (
      path !== printers ||
      typeof body["name"] !== "string" ||
      typeof body["address"] !== "string" ||
      body["model"] !== "snapmaker-u1"
    ) {
      return new Response(null, { status: 400 });
    }
    printer = printerRecord(body["name"], body["address"]);
    return Response.json(printer, { status: 201 });
  };
}
