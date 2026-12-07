import { type FormEvent, useCallback, useEffect, useState } from "react";
import { loginPath } from "../../sign-in/flow";
import { AddProvider } from "./add-provider";
import { ProviderList } from "./provider-list";
import {
  applyPreset,
  blankDraft,
  clearedDraft,
  lastOne,
  lost,
  needProvider,
  type Preset,
  type Provider,
  type ProviderDraft,
  providerBody,
  rejected,
  saveResult,
  toggleResult,
  turnOffLocked,
  unchanged,
  unread,
} from "./providers";

const json = { Accept: "application/json", "Content-Type": "application/json" };

export function IdentityProviders() {
  const [providers, setProviders] = useState<Provider[] | null>(null);
  const [required, setRequired] = useState(false);
  const [presets, setPresets] = useState<Preset[]>([]);
  const [adding, setAdding] = useState(false);
  const [selected, setSelected] = useState("Custom");
  const [draft, setDraft] = useState<ProviderDraft>(blankDraft);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  /** One write at a time; the controls that start one are disabled while it runs. */
  async function write(work: () => Promise<void>) {
    if (busy) return;
    setBusy(true);
    try {
      await work();
    } finally {
      setBusy(false);
    }
  }

  const load = useCallback(async () => {
    const [policyResponse, providersResponse, presetsResponse] = await Promise.all([
      fetch("/api/sign-in-policy", { credentials: "same-origin" }),
      fetch("/api/identity-providers", { credentials: "same-origin" }),
      fetch("/api/identity-presets", { credentials: "same-origin" }),
    ]);
    if ([policyResponse, providersResponse, presetsResponse].some((response) => response.status === 401)) {
      window.location.assign(loginPath("/settings"));
      return;
    }
    if (!policyResponse.ok || !providersResponse.ok || !presetsResponse.ok) {
      setError(unread);
      return;
    }
    setRequired(((await policyResponse.json()) as { required: boolean }).required);
    setProviders((await providersResponse.json()) as Provider[]);
    setPresets((await presetsResponse.json()) as Preset[]);
    setError(null);
  }, []);

  useEffect(() => {
    let stop = false;
    void load().catch(() => {
      if (!stop) setError(unread);
    });
    return () => {
      stop = true;
    };
  }, [load]);

  function choose(preset: Preset | null) {
    setSelected(preset?.name ?? "Custom");
    setDraft(preset ? applyPreset(preset) : blankDraft());
    setNotice(null);
  }

  async function requireSignIn() {
    setNotice(null);
    const result = await post("/api/sign-in-policy", { required: !required }).then(toggleResult, () =>
      toggleResult(null),
    );
    if (result.kind === "unauthorized") {
      window.location.assign(loginPath("/settings"));
      return;
    }
    if (result.kind === "conflict") {
      setNotice(needProvider);
      return;
    }
    if (result.kind === "failed") {
      setNotice(unchanged);
      return;
    }
    setRequired(!required);
  }

  async function toggle(provider: Provider) {
    if (turnOffLocked(required, providers ?? [], provider.id)) return;
    setNotice(null);
    const result = await post(`/api/identity-providers/${provider.id}`, {
      enabled: !provider.enabled,
    }).then(toggleResult, () => toggleResult(null));
    if (result.kind === "unauthorized") {
      window.location.assign(loginPath("/settings"));
      return;
    }
    if (result.kind === "conflict") {
      setNotice(lastOne);
      return;
    }
    if (result.kind === "failed") {
      setNotice(unchanged);
      return;
    }
    await load().catch(() => setError(unread));
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setNotice(null);
    const result = await post("/api/identity-providers", providerBody(draft)).then(saveResult, () => saveResult(null));
    if (result.kind === "unauthorized") {
      window.location.assign(loginPath("/settings"));
      return;
    }
    if (result.kind === "rejected") {
      setNotice(rejected);
      return;
    }
    if (result.kind === "lost") {
      setNotice(lost);
      return;
    }
    discard();
    await load().catch(() => setError(unread));
  }

  function discard() {
    const cleared = clearedDraft();
    setAdding(false);
    setDraft(cleared.draft);
    setSelected(cleared.selected);
    setNotice(null);
  }

  if (adding) {
    return (
      <AddProvider
        presets={presets}
        selected={selected}
        draft={draft}
        notice={notice}
        onSelect={choose}
        onChange={(field, value) => setDraft((current) => ({ ...current, [field]: value }))}
        busy={busy}
        onCancel={discard}
        onSubmit={(event) => {
          event.preventDefault();
          void write(() => save(event));
        }}
      />
    );
  }

  return (
    <ProviderList
      providers={providers}
      required={required}
      notice={notice}
      error={error}
      onAdd={() => {
        setNotice(null);
        setAdding(true);
      }}
      busy={busy}
      onRequire={() => void write(requireSignIn)}
      onToggle={(provider) => void write(() => toggle(provider))}
    />
  );
}

function post(path: string, body: unknown): Promise<number> {
  return fetch(path, {
    method: "POST",
    headers: json,
    body: JSON.stringify(body),
    credentials: "same-origin",
  }).then((response) => response.status);
}
