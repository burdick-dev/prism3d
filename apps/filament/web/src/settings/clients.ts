import type { Mutation, Resource } from "@prism3d/shared/runtime";
import {
  answer,
  day,
  filament,
  httpRefusal,
  list,
  nullableText,
  Refusal,
  record,
  refusal,
  send,
  text,
  unchanged,
} from "./transport";

export type Client = {
  id: string;
  name: string;
  scopes: string[];
  created_at: string;
  last_token_at: string | null;
  last_request_at: string | null;
  last_address: string | null;
};

/** Shown once in the editor; never the value of a runtime query or mutation. */
export type Registration = { id: string; name: string; secret: string };

export const areas = [
  {
    name: "Spools",
    key: "spools",
    what: "Add, edit, mark used up, remove and delete spools, and their tags",
    write: true,
  },
  { name: "Places", key: "places", what: "Places and their spots; move a spool and return it home", write: true },
  { name: "Condition", key: "condition", what: "Filament used, weighings and drying runs", write: true },
  { name: "Catalog", key: "catalog", what: "The catalog's filaments and colors", write: false },
  { name: "Labels", key: "labels", what: "Spool, color and place labels as PNG, SVG or PDF", write: false },
];

export const unread = "API clients could not be read. Reload to try again.";
export const signInFirst =
  "Turn on Require sign-in to register API clients. While the workshop is open, the filament API answers no one. Clients registered before work again once sign-in is back.";
export const lostRegistration =
  "The connection dropped, so the registration could not be confirmed. If the client is listed now, its secret was not shown: revoke it and register it again.";
export const unshown = "The client was registered, but its secret could not be shown. Revoke it and register it again.";

export function scopeLine(scopes: string[]) {
  return areas
    .flatMap(({ name, key }) => {
      const allowed = ["read", "write"].filter((kind) => scopes.includes(`${key}:${kind}`));
      return allowed.length ? [`${name}: ${allowed.join(" and ")}`] : [];
    })
    .join(" · ");
}

export function clientLine(client: Client) {
  const { last_request_at: request, last_token_at: token, last_address: address } = client;
  const use = request
    ? `last request ${day(request)}${address ? `, from ${address}` : ""}`
    : token
      ? `last token ${day(token)}`
      : "no token yet";
  return `Registered ${day(client.created_at)} · ${use}`;
}

const path = "clients";

function isClient(value: unknown): value is Client {
  if (!record(value)) return false;
  const { id, name, scopes, created_at, last_token_at, last_request_at, last_address } = value;
  return (
    text(id) &&
    text(name) &&
    Array.isArray(scopes) &&
    scopes.every(text) &&
    text(created_at) &&
    nullableText(last_token_at) &&
    nullableText(last_request_at) &&
    nullableText(last_address)
  );
}

export const clients: Resource<Client[]> = {
  owner: filament,
  key: [path],
  async read(context) {
    return list((await answer(await send(context, path), unread))["clients"], isClient);
  },
};

type Draft = { name: string; scopes: string[] };
type Registered = { at: "saved"; list: Client[] | undefined; notice?: string } | { at: "lost" };

/** Refresh the whole roster after registration, but deliver the one-time secret only to its editor. */
export function registration(show: (secret: Registration) => void): Mutation<Draft, Registered> {
  return {
    owner: filament,
    record: () => clients.key,
    async write(draft, context) {
      const response = await send(context, path, "POST", draft).catch(() => null);
      if (!response) return { at: "lost" };
      if (response.status !== 201) {
        if ([409, 422].includes(response.status)) throw await refusal(response, unchanged);
        throw httpRefusal(response, unchanged);
      }
      const body = await answer(response, unshown).catch(() => null);
      const current = await clients.read(context).catch((error: unknown) => {
        if (error instanceof Refusal && [401, 403, 404].includes(error.status)) return null;
        return undefined;
      });
      context.signal.throwIfAborted();
      if (current === null) return { at: "saved", list: undefined, notice: unshown };
      if (!body || !text(body["id"]) || !text(body["name"]) || !text(body["secret"])) {
        return { at: "saved", list: current, notice: unshown };
      }
      const id = body["id"];
      if (!current || current.some((client) => client.id === id))
        show({ id, name: body["name"], secret: body["secret"] });
      return { at: "saved", list: current };
    },
    effects(outcome, _, cache) {
      if (outcome.at === "saved" && outcome.list) cache.replace(clients, outcome.list);
      else cache.invalidate(clients.key);
    },
  };
}

export const revoke: Mutation<string, "gone" | "lost" | "closed"> = {
  owner: filament,
  record: (id) => [...clients.key, id],
  async write(id, context) {
    const response = await send(context, `${path}/${encodeURIComponent(id)}`, "DELETE").catch(() => null);
    if (!response) return "lost";
    if (response.status === 403 && response.headers.get("X-Filament-Access") !== "denied") return "closed";
    if (response.status === 204 || response.status === 404) return "gone";
    throw httpRefusal(response, unchanged);
  },
  effects(outcome, _id, cache) {
    if (outcome !== "closed") cache.invalidate(clients.key);
  },
};
