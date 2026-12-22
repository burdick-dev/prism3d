import { authorizationUrl, privateRequest } from "./requests";

const path = "/api/connected-accounts/prusa";
const statuses = ["connected", "expired", "unavailable"] as const;
const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/;

export type Connection = {
  id: string;
  revision: string;
  name: string;
  status: (typeof statuses)[number];
  checked_at: string;
  prusa_connect_verified: boolean;
  printables_verified: boolean;
};

export type Accounts = { enabled: boolean; connections: Connection[]; unavailable?: string | undefined };
export type Destination = "general" | "printers";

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
export type Change = { action: "test" | "disconnect" | "printers"; account: Connection };
export type LocalTarget = { id: string; name: string };
type Pass = { proof: string; local?: LocalTarget | undefined };
export type Check = ({ status: "passed" } & Pass) | { status: "offline" | "unavailable" | "already_added" };
export type Checks = Map<Printer, Check>;
export type Passed = Pick<Printer, "id" | "organization_id" | "name"> & Pass;
export type Enrollment = Omit<Passed, "local"> & { location: string | null; local_id?: string };

export class PrusaError extends Error {
  constructor(
    readonly status: number,
    readonly code?: string,
  ) {
    super(`Prusa request failed (${status})`);
  }
}

function validTimestamp(value: unknown) {
  return typeof value === "string" && Number.isFinite(Date.parse(value));
}

function validConnection(account: Connection) {
  const { id, name, revision, status, checked_at } = account;
  if (![id, revision].every((value) => typeof value === "string" && uuid.test(value))) return false;
  if (!statuses.includes(status)) return false;
  if (typeof name !== "string" || !name.trim()) return false;
  if (!validTimestamp(checked_at)) return false;
  return typeof account.prusa_connect_verified === "boolean" && typeof account.printables_verified === "boolean";
}

export async function readAccounts(signal: AbortSignal): Promise<Accounts> {
  const response = await fetch(path, { ...privateRequest, signal });
  if (response.status === 404) {
    return { enabled: false, connections: [], unavailable: "Prusa Connect is not available on this server." };
  }
  if (response.status !== 200) throw new PrusaError(response.status);
  const { enabled, connections } = await response.json();
  if (typeof enabled !== "boolean" || !Array.isArray(connections) || !connections.every(validConnection)) {
    throw new PrusaError(200);
  }
  if (new Set(connections.map(({ id }) => id)).size !== connections.length) throw new PrusaError(200);
  return {
    enabled,
    connections,
    unavailable: enabled ? undefined : "Prusa Connect needs a working settings key on the workshop server.",
  };
}

// Prusa's printer and organization keys are 1–128 printable ASCII bytes, without spaces.
function validKey(value: unknown) {
  return typeof value === "string" && /^[!-~]{1,128}$/.test(value);
}

function nonempty(value: unknown): value is string {
  return typeof value === "string" && !!value.trim();
}

function validPrinterIdentity({ id, organization_id, name }: Printer) {
  return validKey(id) && (organization_id === null || validKey(organization_id)) && nonempty(name);
}

function validPrinter(printer: Printer) {
  if (!validPrinterIdentity(printer)) return false;
  const { model, online, state, already_added } = printer;
  if (online !== null && typeof online !== "boolean") return false;
  if (already_added !== undefined && typeof already_added !== "boolean") return false;
  return [model, state].every((field) => field === null || typeof field === "string");
}

async function post(action: string, body: object, signal: AbortSignal) {
  const response = await fetch(`${path}/${action}`, {
    ...privateRequest,
    method: "POST",
    signal,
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

export async function connect(
  name: string,
  account: Connection | undefined,
  return_to: Destination,
  signal: AbortSignal,
) {
  const body = { name, return_to, ...(account && target(account)) };
  const response = await post("connect", body, signal);
  if (response.status !== 200) throw new PrusaError(response.status);
  const { authorization_url } = await response.json();
  if (!authorizationUrl("prusa", authorization_url)) throw new PrusaError(200);
  return authorization_url;
}

export async function changeAccount({ action, account }: Change, signal: AbortSignal): Promise<Discovery | undefined> {
  const response = await post(action, target(account), signal);
  if (action !== "printers") {
    if (response.status !== 204) throw new PrusaError(response.status);
    return;
  }
  if (response.status !== 200) throw new PrusaError(response.status);
  const { printers, truncated } = await response.json();
  if (typeof truncated !== "boolean" || !Array.isArray(printers) || !printers.every(validPrinter)) {
    throw new PrusaError(200);
  }
  if (new Set(printers.map(printerKey)).size !== printers.length) throw new PrusaError(200);
  return { printers, truncated };
}

export function printerKey({ id, organization_id }: Pick<Printer, "id" | "organization_id">) {
  return JSON.stringify([organization_id, id]);
}

function passedCheck(proof: unknown, id: unknown, name: unknown): Check {
  if (!nonempty(proof)) throw new PrusaError(200);
  if (id === undefined && name === undefined) return { status: "passed", proof };
  if (typeof id !== "string" || !uuid.test(id) || !nonempty(name)) throw new PrusaError(200);
  return { status: "passed", proof, local: { id, name } };
}

function checked({ status, proof, local_id, local_name }: Record<string, unknown>): Check {
  if (status === "passed") return passedCheck(proof, local_id, local_name);
  if (proof !== undefined || local_id !== undefined || local_name !== undefined) throw new PrusaError(200);
  if (status === "offline" || status === "unavailable" || status === "already_added") return { status };
  throw new PrusaError(200);
}

export async function testPrinters(account: Connection, selected: Printer[], signal: AbortSignal): Promise<Checks> {
  const printers = selected.map(({ id, organization_id }) => ({ id, organization_id }));
  const response = await post("test-printers", { ...target(account), printers }, signal);
  if (response.status !== 200) throw new PrusaError(response.status);
  const { results } = await response.json();
  if (!Array.isArray(results) || results.length !== printers.length) throw new PrusaError(200);
  const checks: Checks = new Map();
  for (const [index, printer] of selected.entries()) {
    const result = results[index];
    if (result?.id !== printer.id || result.organization_id !== printer.organization_id) {
      throw new PrusaError(200);
    }
    checks.set(printer, checked(result));
  }
  return checks;
}

export async function enroll(account: Connection, printers: Enrollment[], signal: AbortSignal) {
  const response = await post("enroll", { ...target(account), printers }, signal);
  if (response.status !== 204) throw new PrusaError(response.status);
}
