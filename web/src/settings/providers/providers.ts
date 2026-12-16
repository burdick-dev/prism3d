export type Provider = {
  id: string;
  name: string;
  protocol: string;
  enabled: boolean;
  issuer_url: string | null;
  authorize_url: string | null;
  token_url: string | null;
  user_url: string | null;
  scope: string | null;
  response_mode: string;
  client_id: string;
};

export type Preset = {
  name: string;
  protocol: string;
  issuer_url: string | null;
  authorize_url: string | null;
  token_url: string | null;
  user_url: string | null;
  scope: string | null;
  response_mode: string;
};

export type ProviderDraft = {
  name: string;
  protocol: string;
  issuer_url: string;
  authorize_url: string;
  token_url: string;
  user_url: string;
  scope: string;
  response_mode: string;
  client_id: string;
  client_secret: string;
};

export function protocolLabel(protocol: string): string {
  if (protocol === "oidc") return "OIDC";
  if (protocol === "oauth2") return "OAuth";
  return protocol;
}

export function blankDraft(): ProviderDraft {
  return {
    name: "",
    protocol: "oidc",
    issuer_url: "",
    authorize_url: "",
    token_url: "",
    user_url: "",
    scope: "",
    response_mode: "query",
    client_id: "",
    client_secret: "",
  };
}

export function clearedDraft(): { selected: string; draft: ProviderDraft } {
  return { selected: "Custom", draft: blankDraft() };
}

export function applyPreset(preset: Preset): ProviderDraft {
  return {
    name: preset.name,
    protocol: preset.protocol,
    issuer_url: preset.issuer_url ?? "",
    authorize_url: preset.authorize_url ?? "",
    token_url: preset.token_url ?? "",
    user_url: preset.user_url ?? "",
    scope: preset.scope ?? "",
    response_mode: preset.response_mode,
    client_id: "",
    client_secret: "",
  };
}

export function turnOffLocked(required: boolean, providers: Pick<Provider, "id" | "enabled">[], id: string): boolean {
  if (!required) return false;
  const provider = providers.find((item) => item.id === id);
  if (!provider?.enabled) return false;
  return providers.filter((item) => item.enabled).length < 2;
}

function optional(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export function providerBody(draft: ProviderDraft) {
  const oauth = draft.protocol === "oauth2";
  return {
    name: draft.name.trim(),
    protocol: draft.protocol,
    issuer_url: oauth ? null : optional(draft.issuer_url),
    authorize_url: oauth ? optional(draft.authorize_url) : null,
    token_url: oauth ? optional(draft.token_url) : null,
    user_url: oauth ? optional(draft.user_url) : null,
    scope: optional(draft.scope),
    response_mode: draft.response_mode,
    client_id: draft.client_id,
    client_secret: draft.client_secret,
    enabled: true,
  };
}

export const unread = "The sign-in providers could not be read.";
export const rejected = "The provider was not saved. Check the addresses, the client ID, and the secret.";
export const lost = "The connection was lost. Check the provider list before trying again.";
export const unchanged = "The provider could not be changed.";
export const lastOne = "Sign-in is required, so the last provider stays on.";
export const needPasskeys =
  "Sign-in needs passkeys, which browsers offer only at an https address with a domain name, or at localhost.";

export type SaveResult = { kind: "saved" } | { kind: "unauthorized" } | { kind: "rejected" } | { kind: "lost" };

export type ToggleResult = { kind: "saved" } | { kind: "unauthorized" } | { kind: "conflict" } | { kind: "failed" };

export function saveResult(status: number | null): SaveResult {
  if (status === null) return { kind: "lost" };
  if (status === 401) return { kind: "unauthorized" };
  if (status === 201) return { kind: "saved" };
  return { kind: "rejected" };
}

export function toggleResult(status: number | null): ToggleResult {
  if (status === 204) return { kind: "saved" };
  // 403: the caller is not signed in, or their way in has gone. Only someone signed in requires
  // sign-in, so either way the answer is to sign in.
  if (status === 401 || status === 403) return { kind: "unauthorized" };
  if (status === 409) return { kind: "conflict" };
  return { kind: "failed" };
}
