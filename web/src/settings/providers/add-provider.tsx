import type { FormEvent, InputHTMLAttributes } from "react";
import { Banner, Button, Field, PageHeader, Select } from "../../ui";
import { type Preset, type ProviderDraft } from "./providers";

export function AddProvider({
  presets,
  selected,
  draft,
  notice,
  busy = false,
  onSelect,
  onChange,
  onCancel,
  onSubmit,
}: {
  presets: Preset[];
  selected: string;
  draft: ProviderDraft;
  notice: string | null;
  busy?: boolean;
  onSelect: (preset: Preset | null) => void;
  onChange: (field: keyof ProviderDraft, value: string) => void;
  onCancel: () => void;
  onSubmit: (event: FormEvent<HTMLFormElement>) => void;
}) {
  const oauth = draft.protocol === "oauth2";
  function text(
    field: keyof ProviderDraft,
    label: string,
    props?: InputHTMLAttributes<HTMLInputElement> & { hint?: string },
  ) {
    return (
      <Field
        label={label}
        value={draft[field]}
        onChange={(event) => onChange(field, event.target.value)}
        {...props}
      />
    );
  }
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
            aria-pressed={selected === preset.name}
            onClick={() => onSelect(preset)}
          >
            {preset.name}
          </button>
        ))}
        <button
          type="button"
          className={selected === "Custom" ? "chip current" : "chip"}
          aria-pressed={selected === "Custom"}
          onClick={() => onSelect(null)}
        >
          Custom
        </button>
      </div>
      <form onSubmit={onSubmit}>
        {text("name", "Name", { required: true })}
        <Select label="Protocol" value={draft.protocol} onChange={(event) => onChange("protocol", event.target.value)}>
          <option value="oidc">OIDC</option>
          <option value="oauth2">OAuth</option>
        </Select>
        {oauth ? (
          <>
            {text("authorize_url", "Authorize")}
            {text("token_url", "Token")}
            {text("user_url", "User")}
          </>
        ) : (
          text("issuer_url", "Issuer")
        )}
        {text("scope", "Scope")}
        <Select label="Response" value={draft.response_mode} onChange={(event) => onChange("response_mode", event.target.value)}>
          <option value="query">query</option>
          <option value="form_post">form_post</option>
        </Select>
        {text("client_id", "Client ID", { required: true, autoComplete: "off" })}
        {text("client_secret", "Client secret", {
          type: "password",
          hint: "Not shown again after it is saved.",
          required: true,
          autoComplete: "off",
        })}
        {notice ? <Banner>{notice}</Banner> : null}
        <div className="actions">
          <Button type="button" variant="secondary" onClick={onCancel}>
            Cancel
          </Button>
          <Button type="submit" disabled={busy}>
            Save provider
          </Button>
        </div>
      </form>
    </section>
  );
}
