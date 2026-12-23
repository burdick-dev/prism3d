import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import {
  type Accounts,
  authorization,
  type Checks,
  type Connection,
  type Discovery,
  type Enrollment,
  type Printer,
  PrusaError,
  printerChecks,
  printerDiscovery,
  problemCode,
  savedAccounts,
} from "./prusa-responses";
import { host } from "./view";

export {
  type Accounts,
  type Check,
  type Checks,
  type Connection,
  type Discovery,
  type Enrollment,
  type Passed,
  type Printer,
  PrusaError,
} from "./prusa-responses";

const path = "connected-accounts/prusa";
const privateRequest = { redirect: "error" } as const;

export type Job =
  | { action: "connect"; name: string; account?: Connection }
  | { action: "test" | "disconnect" | "printers"; account: Connection }
  | { action: "test-printers"; account: Connection; printers: Printer[] }
  | { action: "enroll"; account: Connection; printers: Enrollment[] };

async function readAccounts({ request }: RequestContext): Promise<Accounts> {
  const response = await request(path, privateRequest);
  if (response.status === 404) {
    return { enabled: false, connections: [], unavailable: "Prusa Connect is not available on this server." };
  }
  const { enabled, connections } = await savedAccounts(response);
  if (enabled) return { enabled, connections };
  return { enabled, connections, unavailable: "Prusa Connect needs a working settings key on the workshop server." };
}

// Account names and status are private. A new visible visit must verify them before displaying any answer.
let visit = 0;
export function prusaAccounts(): Resource<Accounts> {
  return { owner: host, key: [path, ++visit], staleTime: Infinity, read: readAccounts };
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
    throw new PrusaError(response.status, problemCode(problem));
  }
  return response;
}

function target({ id, revision }: Connection) {
  return { id, revision };
}

async function connect(context: RequestContext, job: Extract<Job, { action: "connect" }>) {
  const { name, account } = job;
  const response = await post(context, "connect", { name, return_to: "general", ...(account && target(account)) });
  return authorization(response);
}

async function testPrinters(context: RequestContext, account: Connection, selected: Printer[]): Promise<Checks> {
  const printers = selected.map(({ id, organization_id }) => ({ id, organization_id }));
  const response = await post(context, "test-printers", { ...target(account), printers });
  return printerChecks(response, selected);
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
  if (job.action === "printers") return { discovery: await printerDiscovery(response) };
  if (response.status !== 204) throw new PrusaError(response.status);
  return {};
}
