const path = "/api/projects/community-accounts/myminifactory";
const options = { credentials: "same-origin", redirect: "error", cache: "no-store" } as const;
const statuses = ["not_connected", "connected", "expired"] as const;

export type CommunityAccount = {
  enabled: boolean;
  status: (typeof statuses)[number];
  checked_at: number | null;
  revision: string;
};

export type AccountAction = "connect" | "test" | "disconnect";
export type Change = { action: AccountAction; revision: string };

export function canManage(account: CommunityAccount | null | undefined): account is CommunityAccount {
  return !!account && (account.enabled || account.status !== "not_connected");
}

export class AccountError extends Error {
  constructor(readonly status: number) {
    // Never include an upstream error body or an authorization URL.
    super(`Community account request failed (${status})`);
  }
}

function validTime(value: number | null) {
  if (value === null) return true;
  return Number.isSafeInteger(value) && Number.isFinite(new Date(value * 1000).getTime());
}

export async function readCommunityAccount(signal: AbortSignal): Promise<CommunityAccount | null> {
  const response = await fetch(path, { ...options, signal });
  if (response.status === 404) return null;
  if (response.status !== 200) throw new AccountError(response.status);
  return parseAccount(await response.json());
}

function parseAccount({ enabled, status, checked_at, revision }: CommunityAccount) {
  if (typeof enabled !== "boolean" || !statuses.includes(status)) throw new AccountError(200);
  if (!validGrant(revision, checked_at)) throw new AccountError(200);
  return { enabled, status, checked_at, revision };
}

function validGrant(revision: string, time: number | null) {
  return typeof revision === "string" && revision.length > 0 && validTime(time);
}

// Match the exact endpoint before URL parsing can normalize credentials, ports or dot segments.
const authorization =
  /^https:\/\/auth\.myminifactory\.com\/web\/authorize\?(?:[a-zA-Z0-9._~!$&'()*+,;=:@/?-]|%[a-fA-F0-9]{2})+$/;

async function authorizationUrl(response: Response) {
  if (response.status !== 200) throw new AccountError(response.status);
  const { authorization_url: url } = await response.json();
  if (typeof url !== "string" || !authorization.test(url)) throw new AccountError(200);
  return url;
}

export async function updateCommunityAccount({ action, revision }: Change) {
  const response = await fetch(`${path}/${action}`, {
    ...options,
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ revision }),
  });
  if (action === "connect") return authorizationUrl(response);
  if (response.status !== 204) throw new AccountError(response.status);
}
