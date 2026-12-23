import type { Mutation, RequestContext } from "@prism3d/shared/runtime";
import { json, record, refusal } from "../sign-in/session";
import { type Connection, connection, filament, proxies, tailscale } from "./resources";

export type ProxyChange =
  | { readonly kind: "add"; readonly network: string; readonly name: string }
  | { readonly kind: "serve" }
  | { readonly kind: "remove"; readonly ids: readonly string[] };
export type TokenChange =
  | { readonly kind: "save"; readonly secret: string; readonly clientId: string }
  | { readonly kind: "forget" };

export type Notice = { readonly code: string; readonly message: string };
type Outcome =
  | { readonly kind: "done" | "unconfirmed" | "sign-in" }
  | { readonly kind: "refused"; readonly notice: Notice; readonly refresh?: boolean };
type TokenOutcome = Outcome | { readonly kind: "saved"; readonly data: Connection | null };

const unchanged = "Nothing was changed. Try again.";
export const unconfirmed: Notice = {
  code: "unconfirmed",
  message: "The connection dropped, so the change could not be confirmed. The list shows what was saved.",
};

function refused(message = unchanged, refresh = false): Outcome {
  return { kind: "refused", notice: { code: "not_saved", message }, refresh };
}

const jsonHeaders = { "Content-Type": "application/json" };

async function addProxy(
  change: Exclude<ProxyChange, { kind: "remove" }>,
  { request }: RequestContext,
): Promise<Outcome> {
  const serve = change.kind === "serve";
  const response = await request(serve ? "trusted-proxies/tailscale-serve" : "trusted-proxies", {
    method: "POST",
    headers: jsonHeaders,
    body: JSON.stringify(serve ? {} : { network: change.network, name: change.name }),
  }).catch(() => null);
  if (!response) return { kind: "unconfirmed" };
  if (response.status === 401) return { kind: "sign-in" };
  if (response.status === 201) return { kind: "done" };
  return refused([404, 409, 422].includes(response.status) ? await refusal(response, unchanged) : unchanged);
}

async function removeProxies(ids: readonly string[], { request }: RequestContext): Promise<Outcome> {
  const statuses = await Promise.all(
    ids.map((id) =>
      request(`trusted-proxies/${encodeURIComponent(id)}`, {
        method: "DELETE",
      }).then(
        (response) => response.status,
        () => null,
      ),
    ),
  );
  if (statuses.includes(401)) return { kind: "sign-in" };
  if (statuses.includes(null)) return { kind: "unconfirmed" };
  const gone = (status: number | null) => status === 204 || status === 404;
  return statuses.every(gone) ? { kind: "done" } : refused(unchanged, statuses.some(gone));
}

export const changeProxies: Mutation<ProxyChange, Outcome> = {
  owner: filament,
  record: () => proxies.key,
  write(change, context) {
    return change.kind === "remove" ? removeProxies(change.ids, context) : addProxy(change, context);
  },
  effects(outcome, _input, cache) {
    if (outcome.kind === "done" || outcome.kind === "unconfirmed" || (outcome.kind === "refused" && outcome.refresh)) {
      cache.invalidate(proxies.key);
    }
  },
};

async function changeToken(change: TokenChange, { request }: RequestContext): Promise<TokenOutcome> {
  const response = await request(
    "tailscale",
    change.kind === "forget"
      ? { method: "DELETE" }
      : {
          method: "PUT",
          headers: jsonHeaders,
          body: JSON.stringify({ secret: change.secret, client_id: change.clientId || null }),
        },
  ).catch(() => null);
  if (!response) return { kind: "unconfirmed" };
  if (response.status === 401) return { kind: "sign-in" };
  return change.kind === "forget" ? tokenRemoved(response.status) : tokenSaved(response);
}

function tokenRemoved(status: number): TokenOutcome {
  return status === 204 ? { kind: "saved", data: null } : refused();
}

async function tokenSaved(response: Response): Promise<TokenOutcome> {
  if (response.status === 422) return refused(await refusal(response, unchanged));
  const body = response.ok ? await json(response) : null;
  return record(body) && connection(body["connection"]) ? { kind: "saved", data: body["connection"] } : refused();
}

export const changeTailscale: Mutation<TokenChange, TokenOutcome> = {
  owner: filament,
  record: () => tailscale.key,
  write: changeToken,
  effects(outcome, _input, cache) {
    if (outcome.kind === "saved") cache.replace(tailscale, outcome.data);
    if (outcome.kind === "unconfirmed") cache.invalidate(tailscale.key);
    if (outcome.kind === "saved" || outcome.kind === "unconfirmed") {
      cache.invalidate(["tailscale", "devices"], ["spoolman", "addresses"]);
    }
  },
};
