import { day } from "../people/people";

/** A client of the public filament API, as settings lists it (ADR 0021). Its secret is never read back. */
export type Client = {
  id: string;
  name: string;
  scopes: string[];
  created_at: string;
  last_token_at: string | null;
  /** When the client last called the API with a token, and from where, as followed through trusted proxies. */
  last_request_at: string | null;
  last_address: string | null;
};

/** A client just registered, with its secret: shown once, then only its hash is kept. */
export type Registered = Client & { secret: string };

/** An area of the API, and whether a client may read it and change it. */
export type Area = { name: string; key: string; what: string; write: boolean };

export const areas: Area[] = [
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
export const unchanged = "Nothing was changed. Try again.";
export const unconfirmed =
  "The connection dropped, so the change could not be confirmed. The list shows what was saved.";
export const signInFirst =
  "Turn on Require sign-in to register API clients. While the workshop is open, the filament API answers no one. Clients registered before work again once sign-in is back.";
export const lostRegistration =
  "The connection dropped, so the registration could not be confirmed. If the client is listed now, its secret was not shown: revoke it and register it again.";
export const unshown = "The client was registered, but its secret could not be shown. Revoke it and register it again.";
export const noName = "Give the client a name.";
export const noScope = "Choose what the client may do.";

/** What `scopes` allow in one area, in words, or null for nothing. */
function access(area: Area, scopes: string[]): string | null {
  const allowed = ["read", "write"].filter((kind) => scopes.includes(`${area.key}:${kind}`));
  return allowed.length ? `${area.name}: ${allowed.join(" and ")}` : null;
}

/** What a client may do, in words: "Spools: read · Condition: read and write". */
export function scopeLine(scopes: string[]): string {
  return areas
    .map((area) => access(area, scopes))
    .filter(Boolean)
    .join(" · ");
}

/** When a client last used the API and from where, else when it last got a token. */
function lastUse(client: Client): string {
  if (client.last_request_at) {
    const from = client.last_address ? `, from ${client.last_address}` : "";
    return `last request ${day(client.last_request_at)}${from}`;
  }
  return client.last_token_at ? `last token ${day(client.last_token_at)}` : "no token yet";
}

/** When a client was registered, and when and from where it was last used. */
export function clientLine(client: Client): string {
  return `Registered ${day(client.created_at)} · ${lastUse(client)}`;
}

/** Where a client asks for its tokens, on the address this page was opened at. */
export function tokenAddress(origin: string): string {
  return `${origin}/api/filament/v1/token`;
}
