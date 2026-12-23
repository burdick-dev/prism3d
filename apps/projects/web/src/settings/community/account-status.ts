import type { ReadValue } from "@prism3d/shared/runtime";
import {
  type AccountAction,
  AccountError,
  type AccountOutcome,
  type AccountReading,
  type Change,
  type CommunityAccount,
} from "./community-account-api";

const limited = "MyMiniFactory reached its request limit. Try again later.";
const stale = "The saved connection changed. Review its current status before trying again.";
const signIn = "Sign in to the workshop to manage your community accounts.";
export const revocation = "Revoke Prism3D’s access separately on the MyMiniFactory site.";

const returns = new Map([
  ["failed", "Could not connect to MyMiniFactory. Try again."],
  ["cancelled", "MyMiniFactory sign-in was cancelled."],
  ["limited", limited],
  ["stale", stale],
]);

export type Feedback =
  | { readonly kind: "error"; readonly code: string; readonly message: string }
  | { readonly kind: "success"; readonly message: string };

type Confirmation = Exclude<AccountOutcome, { kind: "authorization" }>;
export type Operation = Change & { confirmation?: Confirmation };

export function confirmed(operation: Operation | undefined, read: ReadValue<AccountReading> | undefined) {
  const confirmation = operation?.confirmation;
  if (!operation || confirmation?.refreshAfter === undefined) return;
  const id = readId(read);
  if (id === undefined || id <= confirmation.refreshAfter) return;
  if (confirmation.kind === "refused") return { notice: actionFailure(confirmation.error) };
  const account = read?.status === "ready" ? read.data.account : null;
  return { notice: account ? actionResult(operation, account) : undefined };
}

const problem = (code: string, message: string): Feedback => ({ kind: "error", code, message });

export function callbackNotice(values: readonly string[]): Feedback | undefined {
  const [value, ...others] = values;
  if (value === undefined || others.length) return undefined;
  // Even a `connected` return is not evidence of a grant.
  const message = returns.get(value);
  return message === undefined ? undefined : problem(value, message);
}

export function actionFailure(error: unknown): Feedback {
  if (!(error instanceof AccountError)) return problem("unreachable", "Could not reach MyMiniFactory. Try again.");
  switch (error.status) {
    case 401:
      return problem("signed_out", signIn);
    case 409:
      return problem("stale", stale);
    case 410:
      return problem("inactive", "The MyMiniFactory connection is no longer active. Check its current status.");
    case 429:
      return problem("limited", limited);
    default:
      return problem("update_failed", "Could not update the MyMiniFactory connection. Try again.");
  }
}

function actionResult({ action, account: { revision } }: Change, current: CommunityAccount): Feedback | undefined {
  if (action === "disconnect") {
    if (current.status !== "not_connected") return problem("stale", stale);
    return { kind: "success", message: `Disconnected in Prism3D. ${revocation}` };
  }
  if (current.revision !== revision) return problem("stale", stale);
  return current.status === "connected" ? { kind: "success", message: "Connection test passed." } : undefined;
}

function loadProblem(error: unknown) {
  if (error instanceof AccountError) {
    if (error.status === 401) return { code: "signed_out", message: signIn, retry: false };
    if (error.status === 429) return { code: "limited", message: limited, retry: true };
  }
  return { code: "load_failed", message: "Could not load the MyMiniFactory connection.", retry: true };
}

type AccountProblem = ReturnType<typeof loadProblem>;

export type AccountStatus =
  | { readonly kind: "loading" }
  | { readonly kind: "current"; readonly account: CommunityAccount | null }
  | { readonly kind: "failed"; readonly account: CommunityAccount | null; readonly problem: AccountProblem };

function readId(value: ReadValue<AccountReading> | undefined) {
  if (value?.status === "ready") return value.data.id;
  return value?.status === "failed" && value.error instanceof AccountError ? value.error.readId : undefined;
}

export function accountStatus(value: ReadValue<AccountReading> | undefined): AccountStatus {
  switch (value?.status) {
    case undefined:
    case "loading":
      return { kind: "loading" };
    case "not-installed":
      // The Settings manifest remains authoritative, even if this API cannot be reached.
      return { kind: "failed", account: null, problem: loadProblem(undefined) };
    case "signed-out":
      return { kind: "failed", account: null, problem: loadProblem(new AccountError(401)) };
    case "failed": {
      const problem = loadProblem(value.error);
      return { kind: "failed", account: problem.retry ? (value.data?.account ?? null) : null, problem };
    }
    case "ready":
      return { kind: "current", account: value.data.account };
    default: {
      const unexpected: never = value;
      return unexpected;
    }
  }
}

export function canManage(account: CommunityAccount | null): account is CommunityAccount {
  return account !== null && (account.enabled || account.status !== "not_connected");
}

export function allows(action: AccountAction, account: CommunityAccount) {
  if (action === "disconnect") return account.status !== "not_connected";
  return account.enabled && (action === "connect" || account.status === "connected");
}

export function actionableAccount(status: AccountStatus, action: AccountAction) {
  const account = status.kind === "current" ? status.account : null;
  return account && allows(action, account) ? account : undefined;
}
