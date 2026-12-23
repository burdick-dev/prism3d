import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { host } from "./view";

const path = "connected-accounts/prusa";
const statuses = ["connected", "expired", "unavailable"] as const;
const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/;
const privateRequest = { redirect: "error" } as const;

export type Connection = {
  id: string;
  revision: string;
  name: string;
  status: (typeof statuses)[number];
  checked_at: string;
  prusa_connect_verified: boolean;
  printables_verified: boolean;
};

export type Accounts = { enabled: boolean; connections: Connection[]; unavailable?: string };
export type Printer = {
  id: string;
  organization_id: string | null;
  name: string;
  model: string | null;
  online: boolean | null;
  state: string | null;
  already_added?: boolean;
};
export type Discovery = { printers: Printer[]; truncated: boolean };
type LocalTarget = { id: string; name: string };
type Pass = { proof: string; local?: LocalTarget };
export type Check = ({ status: "passed" } & Pass) | { status: "offline" | "unavailable" | "already_added" };
export type Checks = Map<Printer, Check>;
export type Passed = Pick<Printer, "id" | "organization_id" | "name"> & Pass;
export type Enrollment = Omit<Passed, "local"> & { location: string | null; local_id?: string };
export type Job =
  | { action: "connect"; name: string; account?: Connection }
  | { action: "test" | "disconnect" | "printers"; account: Connection }
  | { action: "test-printers"; account: Connection; printers: Printer[] }
  | { action: "enroll"; account: Connection; printers: Enrollment[] };

export class PrusaError extends Error {
  constructor(
    readonly status: number,
    readonly code?: string,
  ) {
    super(`Prusa request failed (${status})`);
  }
}

function nonempty(value: unknown): value is string {
  return typeof value === "string" && !!value.trim();
}

function validConnection(account: Connection) {
  if (!account) return false;
  const { id, name, revision, status, checked_at } = account;
  return (
    [id, revision].every((value) => typeof value === "string" && uuid.test(value)) &&
    statuses.includes(status) &&
    nonempty(name) &&
    typeof checked_at === "string" &&
    Number.isFinite(Date.parse(checked_at)) &&
    typeof account.prusa_connect_verified === "boolean" &&
    typeof account.printables_verified === "boolean"
  );
}

async function readAccounts({ request }: RequestContext): Promise<Accounts> {
  const response = await request(path, privateRequest);
  if (response.status === 404) {
    return { enabled: false, connections: [], unavailable: "Prusa Connect is not available on this server." };
  }
  if (response.status !== 200) throw new PrusaError(response.status);
  const { enabled, connections } = await response.json();
  if (
    typeof enabled !== "boolean" ||
    !Array.isArray(connections) ||
    !connections.every(validConnection) ||
    new Set(connections.map(({ id }) => id)).size !== connections.length
  ) {
    throw new PrusaError(200);
  }
  if (enabled) return { enabled, connections };
  return { enabled, connections, unavailable: "Prusa Connect needs a working settings key on the workshop server." };
}

// Account names and status are private. A new visible visit must verify them before displaying any answer.
let visit = 0;
export function prusaAccounts(): Resource<Accounts> {
  return { owner: host, key: [path, ++visit], staleTime: Infinity, read: readAccounts };
}

function validKey(value: unknown) {
  return typeof value === "string" && /^[!-~]{1,128}$/.test(value);
}

function validPrinter(printer: Printer) {
  if (!printer) return false;
  const { id, organization_id, name, model, online, state, already_added } = printer;
  return (
    validKey(id) &&
    (organization_id === null || validKey(organization_id)) &&
    nonempty(name) &&
    (online === null || typeof online === "boolean") &&
    (already_added === undefined || typeof already_added === "boolean") &&
    [model, state].every((field) => field === null || typeof field === "string")
  );
}

export function printerKey({ id, organization_id }: Pick<Printer, "id" | "organization_id">) {
  return JSON.stringify([organization_id, id]);
}

async function post(context: RequestContext, action: string, body: object) {
  const response = await context.request(`${path}/${action}`, {
    ...privateRequest,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
  if (!response.ok) {
    const problem = await response.json().catch(() => null);
    throw new PrusaError(response.status, problem?.code);
  }
  return response;
}

function target({ id, revision }: Connection) {
  return { id, revision };
}

function allowedAuthorizationUrl(url: unknown): url is string {
  const prefix = "https://mcp.prusa3d.com/authorize?";
  // Match literally so parsing cannot normalize credentials, a port, or dot segments.
  return (
    typeof url === "string" &&
    url.startsWith(prefix) &&
    /^(?:[a-zA-Z0-9._~!$&'()*+,;=:@/?-]|%[a-fA-F0-9]{2})+$/.test(url.slice(prefix.length))
  );
}

async function connect(context: RequestContext, job: Extract<Job, { action: "connect" }>) {
  const { name, account } = job;
  const response = await post(context, "connect", { name, return_to: "general", ...(account && target(account)) });
  if (response.status !== 200) throw new PrusaError(response.status);
  const { authorization_url } = await response.json();
  if (!allowedAuthorizationUrl(authorization_url)) throw new PrusaError(200);
  return authorization_url;
}

async function discovery(response: Response): Promise<Discovery> {
  if (response.status !== 200) throw new PrusaError(response.status);
  const { printers, truncated } = await response.json();
  if (
    typeof truncated !== "boolean" ||
    !Array.isArray(printers) ||
    !printers.every(validPrinter) ||
    new Set(printers.map(printerKey)).size !== printers.length
  ) {
    throw new PrusaError(200);
  }
  return { printers, truncated };
}

function checked({
  status,
  proof,
  local_id,
  local_name,
}: {
  status?: unknown;
  proof?: unknown;
  local_id?: unknown;
  local_name?: unknown;
}): Check {
  if (status === "passed" && nonempty(proof)) {
    if (local_id === undefined && local_name === undefined) return { status, proof };
    if (typeof local_id === "string" && uuid.test(local_id) && nonempty(local_name)) {
      return { status, proof, local: { id: local_id, name: local_name } };
    }
  }
  if (
    proof === undefined &&
    local_id === undefined &&
    local_name === undefined &&
    (status === "offline" || status === "unavailable" || status === "already_added")
  )
    return { status };
  throw new PrusaError(200);
}

async function testPrinters(context: RequestContext, account: Connection, selected: Printer[]): Promise<Checks> {
  const printers = selected.map(({ id, organization_id }) => ({ id, organization_id }));
  const response = await post(context, "test-printers", { ...target(account), printers });
  if (response.status !== 200) throw new PrusaError(response.status);
  const { results } = await response.json();
  if (!Array.isArray(results) || results.length !== printers.length) throw new PrusaError(200);
  const checks: Checks = new Map();
  for (const [index, printer] of selected.entries()) {
    const result = results[index];
    if (result?.id !== printer.id || result.organization_id !== printer.organization_id) throw new PrusaError(200);
    checks.set(printer, checked(result));
  }
  return checks;
}

export type Result = {
  url?: string;
  discovery?: Discovery;
  checks?: Checks;
  accounts?: Accounts;
  conflict?: PrusaError;
};

export class PrusaReadbackError extends Error {
  constructor(readonly failure: unknown) {
    super("Could not verify the Prusa connections");
  }
}

async function confirmAccounts(context: RequestContext, visitSignal: AbortSignal) {
  visitSignal.throwIfAborted();
  try {
    return await readAccounts(context);
  } catch (error) {
    throw new PrusaReadbackError(error);
  }
}

/** A test/discovery is admitted only after rereading this profile's current connection and revision. */
export function prusaAction(
  resource: Resource<Accounts>,
  task: Job,
  visitSignal: AbortSignal,
  notify: (result: Result) => void,
): Mutation<void, Accounts | undefined> {
  const key = [path, task.account?.id ?? "new"];
  let oneUse: { job: Job; deliver: (result: Result) => void } | undefined = { job: task, deliver: notify };
  return {
    owner: host,
    record: () => key,
    async write(_, context) {
      if (!oneUse) throw new Error("Prusa operation was already used");
      const { job, deliver } = oneUse;
      oneUse = undefined;
      visitSignal.throwIfAborted();
      let result: Result;
      try {
        result = await performAction(context, job);
      } catch (error) {
        if (!(error instanceof PrusaError) || error.status !== 409) throw error;
        result = { conflict: error };
      }
      if ((job.action !== "connect" && job.action !== "enroll") || result.conflict) {
        result.accounts = await confirmAccounts(context, visitSignal);
      }
      context.signal.throwIfAborted();
      visitSignal.throwIfAborted();
      // Authorization URLs and admission proofs are transient and must not enter the mutation cache.
      deliver(result);
      return result.accounts;
    },
    effects(accounts, _, cache) {
      if (accounts && !visitSignal.aborted) cache.replace(resource, accounts);
    },
  };
}

async function performAction(context: RequestContext, job: Job): Promise<Result> {
  if (job.action === "connect") return { url: await connect(context, job) };
  if (job.action === "test-printers") return { checks: await testPrinters(context, job.account, job.printers) };
  const body = job.action === "enroll" ? { ...target(job.account), printers: job.printers } : target(job.account);
  const response = await post(context, job.action, body);
  if (job.action === "printers") return { discovery: await discovery(response) };
  if (response.status !== 204) throw new PrusaError(response.status);
  return {};
}
