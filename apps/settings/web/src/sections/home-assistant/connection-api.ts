import type { Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { answer, host, noContent, type Outcome, object, optionalText, outcome, text } from "./requests";

export const connectionPath = "settings/home-assistant";
const loadError = "Could not read the Home Assistant settings.";

export type Status = {
  state: "unchecked" | "checking" | "connected" | "not_connected" | "disconnected";
  checkedAt?: string | null;
  disconnectedAt?: string | null;
  reason?: string | null;
};

export type Saved = { url: string; revision: string; status: Status };
const unchecked: Status = { state: "unchecked" };

function monitorStatus(value: unknown): Status {
  const { state, checked_at, disconnected_at, reason } = object(value);
  if (state !== "checking" && state !== "connected" && state !== "not_connected" && state !== "disconnected") {
    throw new TypeError("Invalid Home Assistant monitor state");
  }
  return {
    state,
    checkedAt: optionalText(checked_at),
    disconnectedAt: optionalText(disconnected_at),
    reason: optionalText(reason),
  };
}

function savedConnection(value: unknown): Saved | null {
  const { url, token_saved, revision, status } = object(value);
  if (url === null && token_saved === false) return null;
  if (token_saved !== true) throw new TypeError("Invalid saved Home Assistant connection");
  return { url: text(url), revision: text(revision), status: status == null ? unchecked : monitorStatus(status) };
}

export const settingsResource: Resource<Saved | null> = {
  owner: host,
  key: ["home-assistant", "settings"],
  staleTime: 0,
  read: (context) => answer(context, connectionPath, loadError, savedConnection),
};

export const statusResource: Resource<Status> = {
  owner: host,
  key: ["home-assistant", "status"],
  staleTime: 0,
  read: (context) =>
    answer(context, `${connectionPath}/status`, "Could not read Home Assistant status.", monitorStatus),
};

export type ConnectionInput = { url: string; token?: string };

export type Draft = { url: string; token: string; replacing: boolean };
export type Problem = { code: string; message: string };
export const emptyDraft: Draft = { url: "", token: "", replacing: false };

export function normalizeUrl(value: string) {
  const url = URL.parse(value.trim());
  if (!url || !["http:", "https:"].includes(url.protocol) || url.username || url.password || /[?#]/.test(url.href)) {
    return null;
  }
  return url.href.replace(/\/+$/, "");
}

export function canKeepToken(draft: Draft, saved: Saved | null | undefined) {
  const address = normalizeUrl(draft.url);
  return !!saved && (!address || normalizeUrl(saved.url) === address);
}

export function connectionInput(draft: Draft, saved: Saved | null | undefined): ConnectionInput | Problem {
  const url = normalizeUrl(draft.url);
  if (!url) {
    return {
      code: "url_invalid",
      message: "Enter an HTTP or HTTPS Home Assistant URL without credentials, a query, or a fragment.",
    };
  }
  if (canKeepToken(draft, saved) && !draft.replacing) return { url };
  const token = draft.token.trim();
  return token ? { url, token } : { code: "token_missing", message: "Enter a Home Assistant access token." };
}

/** Poll only while this card can use the monitor result, not during a connection write. */
export class StatusPoll {
  private stopTimer: (() => void) | undefined;

  sync(view: Window | null, enabled: boolean, poll: () => void) {
    if (!enabled) this.stop();
    if (!enabled || this.stopTimer || !view) return;
    const id = view.setInterval(() => {
      if (!view.document.hidden) poll();
    }, 10_000);
    this.stopTimer = () => view.clearInterval(id);
  }

  stop() {
    this.stopTimer?.();
    this.stopTimer = undefined;
  }
}

export type ConnectionAction =
  | { kind: "save"; body: ConnectionInput }
  | { kind: "test"; url: string }
  | { kind: "remove"; revision: string };

export type ConnectionResult = Outcome<Saved | null> & { snapshot?: Outcome<Saved | null> };

export const failures = {
  save: "Could not save the Home Assistant connection.",
  test: "Could not test the Home Assistant connection.",
  remove: "Could not remove the Home Assistant connection.",
};

export const connectionChanged = (result: Outcome<unknown>) =>
  !result.ok && result.error.status === 409 && result.error.code === "home_assistant_connection_changed";

async function change(action: ConnectionAction, context: RequestContext): Promise<Saved | null> {
  const fallback = failures[action.kind];
  switch (action.kind) {
    case "save":
      return answer(context, connectionPath, fallback, savedConnection, {
        method: "PUT",
        body: action.body,
        redact: action.body.token,
      });
    case "test":
      return noContent(context, `${connectionPath}/test`, fallback, { method: "POST", body: { url: action.url } });
    case "remove":
      return noContent(context, `${connectionPath}?${new URLSearchParams({ revision: action.revision })}`, fallback, {
        method: "DELETE",
      });
    default:
      return action satisfies never;
  }
}

export const connectionMutation: Mutation<ConnectionAction, ConnectionResult> = {
  owner: host,
  record: () => settingsResource.key,
  async write(action, context) {
    const result = await outcome(() => change(action, context), failures[action.kind]);
    if (!result.ok && result.error.ingressDenied) return result;
    // A saved check only returns 204. Wait for the server's monitored status, not an
    // inferred success, before re-enabling actions. A conflict also needs the new snapshot.
    if (action.kind === "test" || connectionChanged(result)) {
      return { ...result, snapshot: await outcome(() => settingsResource.read(context), loadError) };
    }
    return result;
  },
  effects(result, action, cache) {
    if (result.snapshot?.ok) cache.replace(settingsResource, result.snapshot.data);
    else if (result.ok && action.kind !== "test") cache.replace(settingsResource, result.data);
    else if (result.snapshot) cache.invalidate(settingsResource.key);
  },
};
