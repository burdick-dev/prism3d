const uuid = /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/;

export type Connection = {
  id: string;
  revision: string;
  name: string;
  status: "connected" | "expired" | "unavailable";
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

function isUuid(value: unknown): value is string {
  return typeof value === "string" && uuid.test(value);
}

function isDate(value: unknown) {
  return typeof value === "string" && Number.isFinite(Date.parse(value));
}

function isAccountStatus(status: unknown) {
  return status === "connected" || status === "expired" || status === "unavailable";
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

async function payload(response: Response) {
  if (response.status !== 200) throw new PrusaError(response.status);
  const data: unknown = await response.json();
  if (!record(data)) throw new PrusaError(200);
  return data;
}

export function problemCode(problem: unknown) {
  return record(problem) && typeof problem["code"] === "string" ? problem["code"] : undefined;
}

function validConnection(account: unknown): account is Connection {
  if (!record(account)) return false;
  const { id, name, revision, status, checked_at } = account;
  return (
    [id, revision].every(isUuid) &&
    isAccountStatus(status) &&
    nonempty(name) &&
    isDate(checked_at) &&
    typeof account["prusa_connect_verified"] === "boolean" &&
    typeof account["printables_verified"] === "boolean"
  );
}

export async function savedAccounts(response: Response): Promise<Accounts> {
  const { enabled, connections } = await payload(response);
  if (
    typeof enabled !== "boolean" ||
    !Array.isArray(connections) ||
    !connections.every(validConnection) ||
    new Set(connections.map(({ id }) => id)).size !== connections.length
  ) {
    throw new PrusaError(200);
  }
  return { enabled, connections };
}

export async function authorization(response: Response) {
  const { authorization_url: url } = await payload(response);
  const prefix = "https://mcp.prusa3d.com/authorize?";
  // Match literally so parsing cannot normalize credentials, a port, or dot segments.
  if (
    typeof url !== "string" ||
    !url.startsWith(prefix) ||
    !/^(?:[a-zA-Z0-9._~!$&'()*+,;=:@/?-]|%[a-fA-F0-9]{2})+$/.test(url.slice(prefix.length))
  ) {
    throw new PrusaError(200);
  }
  return url;
}

function validKey(value: unknown) {
  return typeof value === "string" && /^[!-~]{1,128}$/.test(value);
}

function nullableKey(value: unknown) {
  return value === null || validKey(value);
}

function nullableBoolean(value: unknown) {
  return value === null || typeof value === "boolean";
}

function optionalBoolean(value: unknown) {
  return value === undefined || typeof value === "boolean";
}

function nullableString(value: unknown) {
  return value === null || typeof value === "string";
}

function validPrinter(printer: unknown): printer is Printer {
  if (!record(printer)) return false;
  const { id, organization_id, name, model, online, state, already_added } = printer;
  return (
    validKey(id) &&
    nullableKey(organization_id) &&
    nonempty(name) &&
    nullableBoolean(online) &&
    optionalBoolean(already_added) &&
    [model, state].every(nullableString)
  );
}

function printerKey({ id, organization_id }: Printer) {
  return JSON.stringify([organization_id, id]);
}

export async function printerDiscovery(response: Response): Promise<Discovery> {
  const { printers, truncated } = await payload(response);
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

function localTarget(id: unknown, name: unknown): LocalTarget | undefined {
  if (id === undefined && name === undefined) return undefined;
  if (isUuid(id) && nonempty(name)) return { id, name };
  throw new PrusaError(200);
}

function isFailedCheck(status: unknown) {
  return status === "offline" || status === "unavailable" || status === "already_added";
}

function checked({ status, proof, local_id, local_name }: Record<string, unknown>): Check {
  const local = localTarget(local_id, local_name);
  if (status === "passed" && nonempty(proof)) return { status, proof, ...(local && { local }) };
  if (proof !== undefined || local) throw new PrusaError(200);
  if (isFailedCheck(status)) return { status };
  throw new PrusaError(200);
}

export async function printerChecks(response: Response, selected: Printer[]): Promise<Checks> {
  const { results } = await payload(response);
  if (!Array.isArray(results) || results.length !== selected.length) throw new PrusaError(200);
  const checks: Checks = new Map();
  for (const [index, printer] of selected.entries()) {
    const result: unknown = results[index];
    if (!record(result) || result["id"] !== printer.id || result["organization_id"] !== printer.organization_id)
      throw new PrusaError(200);
    checks.set(printer, checked(result));
  }
  return checks;
}
