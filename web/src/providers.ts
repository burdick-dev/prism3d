export type SignInChoice = {
  id: string;
  name: string;
};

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

const failed =
  "Sign-in did not finish. Nothing was saved. Try again.";

export function signInError(error: string | null): string | null {
  if (error === "denied" || error === "unavailable") return failed;
  return null;
}

export function signInStart(id: string, next: string): string {
  const params = new URLSearchParams({ provider: id, next });
  return `/login/start?${params.toString()}`;
}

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

export function turnOffLocked(providers: Pick<Provider, "id" | "enabled">[], id: string): boolean {
  const provider = providers.find((item) => item.id === id);
  if (!provider?.enabled) return false;
  return providers.filter((item) => item.enabled).length < 2;
}

function optional(value: string): string | null {
  const trimmed = value.trim();
  return trimmed === "" ? null : trimmed;
}

export function providerBody(draft: ProviderDraft) {
  return {
    name: draft.name.trim(),
    protocol: draft.protocol,
    issuer_url: optional(draft.issuer_url),
    authorize_url: optional(draft.authorize_url),
    token_url: optional(draft.token_url),
    user_url: optional(draft.user_url),
    scope: optional(draft.scope),
    response_mode: draft.response_mode,
    client_id: draft.client_id,
    client_secret: draft.client_secret,
    enabled: true,
  };
}
