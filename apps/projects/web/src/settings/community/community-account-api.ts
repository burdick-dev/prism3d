import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { projectsOwner } from "../owner";

const path = "community-accounts/myminifactory";
const key = ["community-account", "myminifactory"] as const;
const privateRequest = { redirect: "error" } as const;
const authorizationEndpoint = "https://auth.myminifactory.com/web/authorize?";
const authorizationQuery = /^(?:[a-zA-Z0-9._~!$&'()*+,;=:@/?-]|%[a-fA-F0-9]{2})+$/;
const accountStatuses = ["not_connected", "connected", "expired"] as const;
let lastRead = 0;

export type CommunityAccount = {
  readonly enabled: boolean;
  readonly status: (typeof accountStatuses)[number];
  readonly checked_at: number | null;
  readonly revision: string;
};

export type AccountAction = "connect" | "test" | "disconnect";
export type Change = { readonly action: AccountAction; readonly account: CommunityAccount };

export type AccountReading = { readonly id: number; readonly account: CommunityAccount | null };
export type AccountOutcome =
  | { readonly kind: "authorization"; readonly takeUrl: () => string | undefined }
  | { readonly kind: "updated"; readonly refreshAfter: number }
  | { readonly kind: "refused"; readonly error: AccountError; readonly refreshAfter?: number };

export class AccountError extends Error {
  constructor(
    readonly status: number,
    readonly readId?: number,
  ) {
    // Never include an upstream error body or an authorization URL.
    super(`Community account request failed (${status})`);
  }
}

function record(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function validTime(value: unknown): value is number | null {
  return (
    value === null ||
    (typeof value === "number" && Number.isSafeInteger(value) && Number.isFinite(new Date(value * 1000).getTime()))
  );
}

function validStatus(value: unknown): value is CommunityAccount["status"] {
  return accountStatuses.some((status) => status === value);
}

function parseAccount(value: unknown): CommunityAccount {
  if (!record(value)) throw new AccountError(200);
  const { enabled, status, checked_at, revision } = value;
  if (typeof enabled !== "boolean" || !validStatus(status)) throw new AccountError(200);
  if (!validTime(checked_at) || typeof revision !== "string" || !revision) throw new AccountError(200);
  return { enabled, status, checked_at, revision };
}

async function readAccount({ request }: RequestContext): Promise<AccountReading> {
  // An explicit test can read the same status/revision/time twice in one second.
  // Only a request started after that write can confirm the result.
  const id = ++lastRead;
  try {
    const response = await request(path, privateRequest);
    if (response.status === 404) return { id, account: null };
    if (response.status !== 200) throw new AccountError(response.status);
    return { id, account: parseAccount(await privateJson(response)) };
  } catch (error) {
    throw new AccountError(error instanceof AccountError ? error.status : 0, id);
  }
}

async function authorization(response: Response): Promise<AccountOutcome> {
  const value = await privateJson(response);
  const url = record(value) ? value["authorization_url"] : undefined;
  // Require the exact endpoint before the browser can normalize ports or path segments.
  if (
    typeof url === "string" &&
    url.startsWith(authorizationEndpoint) &&
    authorizationQuery.test(url.slice(authorizationEndpoint.length))
  ) {
    // Consume the authorization address rather than keeping it in the mutation cache.
    let target: string | undefined = url;
    return {
      kind: "authorization",
      takeUrl: () => {
        const url = target;
        target = undefined;
        return url;
      },
    };
  }
  return { kind: "refused", error: new AccountError(200) };
}

async function privateJson(response: Response): Promise<unknown> {
  try {
    return await response.json();
  } catch {
    throw new AccountError(response.status);
  }
}

async function writeAccount({ action, account }: Change, context: RequestContext): Promise<AccountOutcome> {
  const response = await context.request(`${path}/${action}`, {
    ...privateRequest,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ revision: account.revision }),
  });
  const { status } = response;
  if (action === "connect" && status === 200) return authorization(response);
  if (action !== "connect" && status === 204) return { kind: "updated", refreshAfter: lastRead };
  const error = new AccountError(status);
  if (status === 409 || status === 410) return { kind: "refused", error, refreshAfter: lastRead };
  return { kind: "refused", error };
}

export const communityAccount: Resource<AccountReading> = {
  owner: projectsOwner,
  key,
  staleTime: 0,
  read: readAccount,
};

export const changeCommunityAccount: Mutation<Change, AccountOutcome> = {
  owner: projectsOwner,
  record: () => key,
  write: writeAccount,
  effects(outcome, _, cache) {
    if (outcome.kind !== "authorization" && outcome.refreshAfter !== undefined) cache.invalidate(key);
  },
};
