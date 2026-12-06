import { useEffect, useState, type FormEvent } from "react";
import {
  applyPreset,
  blankDraft,
  protocolLabel,
  providerBody,
  turnOffLocked,
  type Preset,
  type Provider,
  type ProviderDraft,
} from "./providers";
import { Banner, Button, Field, PageHeader } from "./ui";

const rejected = "The provider was not saved. Check the addresses, the client ID, and the secret.";
const lost = "The connection was lost. Check the provider list before trying again.";
const unchanged = "The provider could not be changed.";
const lastOne = "The last sign-in provider has to stay on.";

export function Settings() {
  const [providers, setProviders] = useState<Provider[] | null>(null);
  const [presets, setPresets] = useState<Preset[]>([]);
  const [adding, setAdding] = useState(false);
  const [selected, setSelected] = useState("Custom");
  const [draft, setDraft] = useState<ProviderDraft>(blankDraft);
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function load() {
    const [providersResponse, presetsResponse] = await Promise.all([
      fetch("/api/identity-providers", { credentials: "same-origin" }),
      fetch("/api/identity-presets", { credentials: "same-origin" }),
    ]);
    if (providersResponse.status === 401 || presetsResponse.status === 401) {
      window.location.assign("/login?next=/settings");
      return;
    }
    if (!providersResponse.ok || !presetsResponse.ok) {
      setError("The sign-in providers could not be read.");
      return;
    }
    setProviders((await providersResponse.json()) as Provider[]);
    setPresets((await presetsResponse.json()) as Preset[]);
    setError(null);
  }

  useEffect(() => {
    let stop = false;
    void load().catch(() => {
      if (!stop) setError("The sign-in providers could not be read.");
    });
    return () => {
      stop = true;
    };
  }, []);

  function choose(preset: Preset) {
    setSelected(preset.name);
    setDraft(applyPreset(preset));
    setNotice(null);
  }

  function update(field: keyof ProviderDraft, value: string) {
    setDraft((current) => ({ ...current, [field]: value }));
  }

  async function toggle(provider: Provider) {
    if (turnOffLocked(providers ?? [], provider.id)) return;
    setNotice(null);
    try {
      const response = await fetch(`/api/identity-providers/${provider.id}`, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ enabled: !provider.enabled }),
        credentials: "same-origin",
      });
      if (response.status === 401) {
        window.location.assign("/login?next=/settings");
        return;
      }
      if (response.status === 409) {
        setNotice(lastOne);
        return;
      }
      if (!response.ok) {
        setNotice(unchanged);
        return;
      }
    } catch {
      setNotice(unchanged);
      return;
    }
    await load().catch(() => setError("The sign-in providers could not be read."));
  }

  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setNotice(null);
    try {
      const response = await fetch("/api/identity-providers", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify(providerBody(draft)),
        credentials: "same-origin",
      });
      if (response.status === 401) {
        window.location.assign("/login?next=/settings");
        return;
      }
      if (!response.ok) {
        setNotice(rejected);
        return;
      }
    } catch {
      setNotice(lost);
      return;
    }
    setAdding(false);
    setDraft(blankDraft());
    setSelected("Custom");
    await load().catch(() => setError("The sign-in providers could not be read."));
  }

  if (adding) {
    return (
      <section className="add">
        <PageHeader
          title="Add provider"
          detail="A preset fills the addresses. You still enter the client ID and secret. GitHub also fills the authorize, token, and user addresses."
        />
        <div className="chips">
          {presets.map((preset) => (
            <button
              key={preset.name}
              type="button"
              className={selected === preset.name ? "chip current" : "chip"}
              onClick={() => choose(preset)}
            >
              {preset.name}
            </button>
          ))}
          <button
            type="button"
            className={selected === "Custom" ? "chip current" : "chip"}
            onClick={() => {
              setSelected("Custom");
              setDraft(blankDraft());
            }}
          >
            Custom
          </button>
        </div>
        <form onSubmit={save}>
          <Field label="Name" value={draft.name} onChange={(event) => update("name", event.target.value)} required />
          <label>
            Protocol
            <select value={draft.protocol} onChange={(event) => update("protocol", event.target.value)}>
              <option value="oidc">OIDC</option>
              <option value="oauth2">OAuth</option>
            </select>
          </label>
          {draft.protocol === "oauth2" ? (
            <>
              <Field label="Authorize" value={draft.authorize_url} onChange={(event) => update("authorize_url", event.target.value)} />
              <Field label="Token" value={draft.token_url} onChange={(event) => update("token_url", event.target.value)} />
              <Field label="User" value={draft.user_url} onChange={(event) => update("user_url", event.target.value)} />
            </>
          ) : (
            <Field label="Issuer" value={draft.issuer_url} onChange={(event) => update("issuer_url", event.target.value)} />
          )}
          <Field label="Scope" value={draft.scope} onChange={(event) => update("scope", event.target.value)} />
          <label>
            Response
            <select value={draft.response_mode} onChange={(event) => update("response_mode", event.target.value)}>
              <option value="query">query</option>
              <option value="form_post">form_post</option>
            </select>
          </label>
          <Field label="Client ID" value={draft.client_id} onChange={(event) => update("client_id", event.target.value)} required autoComplete="off" />
          <Field
            label="Client secret"
            type="password"
            value={draft.client_secret}
            onChange={(event) => update("client_secret", event.target.value)}
            hint="Not shown again after it is saved."
            required
            autoComplete="off"
          />
          {notice ? <Banner>{notice}</Banner> : null}
          <div className="actions">
            <Button type="button" variant="secondary" onClick={() => setAdding(false)}>
              Cancel
            </Button>
            <Button type="submit">Save provider</Button>
          </div>
        </form>
      </section>
    );
  }

  return (
    <section>
      <PageHeader
        title="Settings"
        action={
          <Button
            type="button"
            onClick={() => {
              setNotice(null);
              setAdding(true);
            }}
          >
            Add provider
          </Button>
        }
      />
      <div className="section-head">
        <h2>Sign-in</h2>
        <p>Providers a person can use. A saved client secret is not shown again.</p>
      </div>
      {error ? <Banner>{error}</Banner> : null}
      {notice ? <Banner>{notice}</Banner> : null}
      <div className="providers">
        {providers?.map((provider) => {
          const locked = turnOffLocked(providers, provider.id);
          return (
            <article key={provider.id} className="provider">
              <div>
                <p className="provider-name">{provider.name}</p>
                <p>
                  {protocolLabel(provider.protocol)}
                  {locked ? " · The last provider stays on" : ""}
                </p>
              </div>
              <button
                type="button"
                className="switch"
                role="switch"
                aria-checked={provider.enabled}
                aria-label={`${provider.enabled ? "Turn off" : "Turn on"} ${provider.name}`}
                disabled={locked}
                onClick={() => void toggle(provider)}
              />
            </article>
          );
        })}
      </div>
    </section>
  );
}
