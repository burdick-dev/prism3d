import type { RequestContext, Resource } from "@prism3d/shared/runtime";
import { json, listOf, nullableText, record, SettingsReadError, text } from "../sign-in/session";

export const filament = { id: "filament" };

interface Proxy {
  readonly id: string;
  readonly name: string;
  readonly network: string;
  readonly created_at: string;
  readonly last_forwarded_at: string | null;
}

export interface Proxies {
  readonly proxies: readonly Proxy[];
  readonly seen_from: string | null;
}

export interface Connection {
  readonly kind: "access_token" | "oauth_client";
  readonly saved_at: string;
  readonly tailnet: string | null;
  readonly read_at: string | null;
  readonly read_failure: string | null;
  readonly devices: number;
}

function proxy(value: unknown): value is Proxy {
  return (
    record(value) &&
    text(value["id"]) &&
    text(value["name"]) &&
    text(value["network"]) &&
    text(value["created_at"]) &&
    nullableText(value["last_forwarded_at"])
  );
}

export function connection(value: unknown): value is Connection {
  if (!record(value)) return false;
  const kind = value["kind"];
  return (
    (kind === "access_token" || kind === "oauth_client") &&
    text(value["saved_at"]) &&
    nullableText(value["tailnet"]) &&
    nullableText(value["read_at"]) &&
    nullableText(value["read_failure"]) &&
    Number.isSafeInteger(value["devices"])
  );
}

async function bodyAt({ request }: RequestContext, path: string) {
  const response = await request(path);
  if (!response.ok) throw new SettingsReadError(response.status);
  return json(response);
}

export const proxies: Resource<Proxies> = {
  owner: filament,
  key: ["trusted-proxies"],
  async read(context) {
    const body = await bodyAt(context, "trusted-proxies");
    if (!record(body) || !listOf(body["proxies"], proxy) || !nullableText(body["seen_from"])) {
      throw new Error("Invalid trusted proxies");
    }
    return { proxies: body["proxies"], seen_from: body["seen_from"] };
  },
};

export const tailscale: Resource<Connection | null> = {
  owner: filament,
  key: ["tailscale", "connection"],
  async read(context) {
    const body = await bodyAt(context, "tailscale");
    if (!record(body)) throw new Error("Invalid Tailscale connection");
    const data = body["connection"];
    if (data === null) return null;
    if (!connection(data)) throw new Error("Invalid Tailscale connection");
    return data;
  },
};
