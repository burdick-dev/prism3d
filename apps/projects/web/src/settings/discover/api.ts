import type { BrowserRuntime, Mutation, RequestContext, Resource, WriteEffects } from "@prism3d/shared/runtime";
import { projectsOwner } from "../owner";

export type Community = { domain: string; name: string };
export type SearchProvider = {
  id: string;
  name: string;
  key_url: string | null;
  terms_url: string | null;
  has_api_key: boolean;
  key_needs_replacement: boolean;
  key_refused?: boolean;
  connection_revision: string;
  checked_at: number | null;
  connection_error: string | null;
};
export type DiscoverSettings = {
  providers: SearchProvider[];
  default_provider?: string | null;
  credentials_available: boolean;
  communities: (Community & { custom: boolean })[];
};
export type SettingsAction =
  | { action: "save_provider"; provider: string; api_key: string }
  | { action: "remove_provider"; provider: string; connection_revision: string }
  | { action: "set_default_provider"; default_provider: string | null }
  | { action: "add_community"; community: Community }
  | { action: "remove_community"; domain: string };
export type Engines = { available: string[] | null; selected: string[] };
type EngineHealth = { partial: boolean; failed_engines: string[] };

export class DiscoverError extends Error {
  constructor(readonly status: number) {
    // Never surface a provider/proxy response that could contain private request data.
    super(`Discover request failed (${status})`);
  }
}

function requireSuccess(response: Response) {
  if (!response.ok) throw new DiscoverError(response.status);
}

function json(method: string, body: unknown): RequestInit {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) };
}

const settingsPath = "discover/settings";
const enginesPath = "discover/searxng";

export const discoverSettings: Resource<DiscoverSettings> = {
  owner: projectsOwner,
  key: ["discover", "settings"],
  async read({ request, session }) {
    if (session.access.role === "guest") throw new DiscoverError(401);
    const response = await request(settingsPath);
    requireSuccess(response);
    const settings: DiscoverSettings | null = await response.json();
    if (
      !Array.isArray(settings?.providers) ||
      !Array.isArray(settings.communities) ||
      typeof settings.credentials_available !== "boolean"
    ) {
      throw new DiscoverError(response.status);
    }
    return settings;
  },
};

export const engineCatalog: Resource<Engines | null> = {
  owner: projectsOwner,
  key: ["discover", "engines"],
  async read({ request }) {
    const response = await request(enginesPath);
    if (response.status === 404) return null;
    requireSuccess(response);
    const catalog: Engines | null = await response.json();
    if (!catalog || !stringList(catalog.selected) || (catalog.available !== null && !stringList(catalog.available))) {
      throw new DiscoverError(response.status);
    }
    return catalog;
  },
};

function stringList(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((item) => typeof item === "string");
}

type Reload<T> = { state: "fresh"; data: T } | { state: "unread" };

// These actions need the authoritative answer before acknowledging a saved
// connection or resolving a conflict. Only the full GET response replaces a read.
async function reload<T>(resource: Resource<T>, context: RequestContext): Promise<Reload<T>> {
  try {
    return { state: "fresh", data: await resource.read(context) };
  } catch {
    return { state: "unread" };
  }
}

function refresh<T>(cache: WriteEffects, resource: Resource<T>, result?: Reload<T>) {
  if (!result) return;
  if (result.state === "fresh") cache.replace(resource, result.data);
  else cache.invalidate(resource.key);
}

type Write =
  | { status: "saved"; latest: Reload<DiscoverSettings> }
  | { status: "conflict"; latest?: Reload<DiscoverSettings> }
  | { status: "invalid" | "rate-limited" };

type DiscoverWrite = { change: SettingsAction | undefined };

const saveDiscover: Mutation<DiscoverWrite, Write> = {
  owner: projectsOwner,
  record: () => discoverSettings.key,
  async write(input, context) {
    const update = input.change;
    if (!update) throw new TypeError("Missing Discover settings change");
    const response = await context.request(settingsPath, json("PUT", update));
    switch (response.status) {
      case 204:
        return { status: "saved", latest: await reload(discoverSettings, context) };
      case 409:
        return "provider" in update
          ? { status: "conflict", latest: await reload(discoverSettings, context) }
          : { status: "conflict" };
      case 422:
        return { status: "invalid" };
      case 429:
        return { status: "rate-limited" };
      default:
        throw new DiscoverError(response.status);
    }
  },
  effects: (outcome, _, cache) => {
    if ("latest" in outcome) refresh(cache, discoverSettings, outcome.latest);
  },
};

export async function updateDiscover(runtime: BrowserRuntime, change: SettingsAction) {
  const input: DiscoverWrite = { change };
  try {
    return await runtime.mutate(saveDiscover, input);
  } finally {
    // A completed Query Core mutation may retain the input. Never retain a submitted key there.
    input.change = undefined;
  }
}

export type ProviderTest = {
  status: "verified" | "conflict" | "rate-limited" | "failed";
  latest?: Reload<DiscoverSettings>;
};

export const testProvider: Mutation<string, ProviderTest> = {
  owner: projectsOwner,
  record: () => discoverSettings.key,
  async write(provider, context) {
    const response = await context.request("discover/test", json("POST", { provider }));
    const status = checkStatus(response.status);
    return { status, latest: await reload(discoverSettings, context) };
  },
  effects: (outcome, _, cache) => refresh(cache, discoverSettings, outcome.latest),
};

function checkStatus(status: number): ProviderTest["status"] {
  switch (status) {
    case 204:
      return "verified";
    case 409:
      return "conflict";
    case 429:
      return "rate-limited";
    case 401:
      throw new DiscoverError(status);
    default:
      return "failed";
  }
}

export const saveEngines: Mutation<string[], Reload<Engines | null>> = {
  owner: projectsOwner,
  record: () => engineCatalog.key,
  async write(engines, context) {
    requireSuccess(await context.request(enginesPath, json("PUT", { engines })));
    return reload(engineCatalog, context);
  },
  effects: (outcome, _, cache) => refresh(cache, engineCatalog, outcome),
};

export const testEngines: Mutation<void, EngineHealth | "rate-limited"> = {
  owner: projectsOwner,
  record: () => engineCatalog.key,
  async write(_, { request }) {
    const response = await request("discover/test", json("POST", { provider: "searxng" }));
    if (response.status === 429) return "rate-limited";
    if (response.status === 204) return { partial: false, failed_engines: [] };
    requireSuccess(response);
    const result: EngineHealth = await response.json();
    if (typeof result?.partial !== "boolean" || !stringList(result.failed_engines)) {
      throw new DiscoverError(response.status);
    }
    return result;
  },
};
