import { QueryClient, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { signInToSettings } from "../paths";
import {
  type AccountAction,
  AccountError,
  type Change,
  type CommunityAccount,
  canManage,
  readCommunityAccount,
  updateCommunityAccount,
} from "./community-account-api";

const limited = "MyMiniFactory reached its request limit. Try again later.";
const stale = "The saved connection changed. Review its current status before trying again.";
const signIn = "Sign in to the workshop to manage your community accounts.";
export const revocation = "Revoke Prism3D’s access separately on the MyMiniFactory site.";
const returns: Record<string, string> = {
  failed: "Could not connect to MyMiniFactory. Try again.",
  cancelled: "MyMiniFactory sign-in was cancelled.",
  limited,
  stale,
};

/** `code` names an error for a test; the message is what a person reads. */
type Feedback = { kind: "error" | "success"; message: string; code?: string };

export function callbackNotice(values: string[]): Feedback | undefined {
  const [value, ...others] = values;
  if (value === undefined || others.length) return;
  // Even a `connected` return is not evidence of a grant. Only show the status read from Settings.
  const message = Object.hasOwn(returns, value) ? returns[value] : undefined;
  if (message !== undefined) return { kind: "error", message, code: value };
  return undefined;
}

function failure(error: unknown): Feedback {
  const kind = "error";
  if (!(error instanceof AccountError)) {
    return { kind, code: "unreachable", message: "Could not reach MyMiniFactory. Try again." };
  }
  const known: Record<number, Feedback> = {
    401: { kind, code: "signed_out", message: signIn },
    409: { kind, code: "stale", message: stale },
    410: {
      kind,
      code: "inactive",
      message: "The MyMiniFactory connection is no longer active. Check its current status.",
    },
    429: { kind, code: "limited", message: limited },
  };
  return (
    known[error.status] ?? {
      kind,
      code: "update_failed",
      message: "Could not update the MyMiniFactory connection. Try again.",
    }
  );
}

function result({ action, revision }: Change, account: CommunityAccount): Feedback | undefined {
  if (action === "disconnect") {
    if (account.status !== "not_connected") return { kind: "error", message: stale, code: "stale" };
    return { kind: "success", message: `Disconnected in Prism3D. ${revocation}` };
  }
  return testResult(account, revision);
}

function testResult(account: CommunityAccount, revision: string): Feedback | undefined {
  if (account.revision !== revision) return { kind: "error", message: stale, code: "stale" };
  return account.status === "connected" ? { kind: "success", message: "Connection test passed." } : undefined;
}

function useAccountStatus(client: QueryClient) {
  return useQuery(
    {
      queryKey: ["community-account", "myminifactory"],
      queryFn: ({ signal }) => readCommunityAccount(signal),
      retry: false,
      refetchOnWindowFocus: false,
      refetchOnReconnect: false,
    },
    client,
  );
}

export function useCommunityAccount(initialNotice?: Feedback) {
  const [client] = useState(() => new QueryClient());
  const query = useAccountStatus(client);
  const [notice, setNotice] = useState(initialNotice);
  const [dialog, setDialog] = useState<"connect" | "disconnect">();
  const mutation = useMutation(
    {
      networkMode: "always",
      gcTime: 0,
      mutationFn: async (change: Change) => {
        const url = await updateCommunityAccount(change);
        if (url) return url;
        const latest = await query.refetch();
        if (latest.isSuccess && latest.data) setNotice(result(change, latest.data));
        return undefined;
      },
      onError: async (error) => {
        if (!(error instanceof AccountError)) return;
        if ([409, 410].includes(error.status)) await query.refetch();
      },
    },
    client,
  );

  function submit(action: AccountAction) {
    if (!query.data || mutation.isPending) return;
    setNotice(undefined);
    mutation.mutate(
      { action, revision: query.data.revision },
      {
        onSuccess: (url) => {
          if (url) {
            mutation.reset();
            window.location.assign(url);
          }
        },
        onError: (error) => {
          if (error instanceof AccountError && error.status === 401) signInToSettings();
          setNotice(failure(error));
        },
        onSettled: () => setDialog(undefined),
      },
    );
  }

  return {
    query,
    dialog,
    setDialog,
    submit,
    notice,
    busy: mutation.isPending,
    unavailable: !query.isPending && !canManage(query.data),
  };
}

export type AccountState = ReturnType<typeof useCommunityAccount>;

export function loadProblem(error: Error) {
  const status = error instanceof AccountError ? error.status : undefined;
  if (status === 401) return { code: "signed_out", message: signIn, retry: false };
  if (status === 429) return { code: "limited", message: limited, retry: true };
  return { code: "load_failed", message: "Could not load the MyMiniFactory connection.", retry: true };
}
