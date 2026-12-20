import { type FormEvent, type ReactNode, useEffect, useRef, useState } from "react";
import type { SearchProviderInfo, SettingsAction } from "../../projects/data/api";
import { Banner, Button, Field } from "../../ui";
import { SettingsDialog } from "../settings-dialog";
import { requestLimit, type useEditor } from "./use-editor";
import type { useProviderCheck } from "./use-provider-check";

type DialogProps = {
  provider: SearchProviderInfo;
  saved: boolean;
  vault: boolean;
  editor: ReturnType<typeof useEditor>;
  check: ReturnType<typeof useProviderCheck>;
  close: () => void;
  fallbackFocus: () => HTMLElement | null;
  children: ReactNode;
};

type Mode = "Manage" | "Edit" | "Add" | "Remove";
type PanelProps = DialogProps & { mode: Mode; change: (mode: Mode) => void; cancel: () => void };
type FormProps = Pick<PanelProps, "provider" | "saved" | "editor" | "cancel"> & {
  submit: (action: SettingsAction) => void;
};

export function ProviderDialog(props: DialogProps) {
  const { provider, saved, editor, check, close, fallbackFocus } = props;
  const [mode, setMode] = useState<Mode>(saved ? "Manage" : "Add");
  const { busy, feedback, clear } = editor;

  function cancel() {
    clear();
    close();
  }

  return (
    <SettingsDialog
      className="provider-dialog"
      heading={`${mode} ${provider.name}`}
      busy={busy || check.busy}
      onCancel={cancel}
      fallbackFocus={fallbackFocus}
    >
      <ProviderPanel {...props} mode={mode} change={setMode} cancel={cancel} />
      {feedback?.kind === "provider-error" && <Banner>{feedback.message}</Banner>}
    </SettingsDialog>
  );
}

function ProviderPanel(props: PanelProps) {
  async function submit(action: SettingsAction) {
    if (await props.editor.save(action)) props.close();
  }

  if (props.mode === "Manage") return <Summary {...props} />;
  if (props.mode === "Remove") return <RemoveKey {...props} submit={submit} />;
  return <KeyForm {...props} submit={submit} />;
}

function RemoveKey({ provider, editor, cancel, submit }: FormProps) {
  const { id, connection_revision } = provider;
  return (
    <>
      <p>
        Remove the {provider.name} key from your profile? Discover won’t use this provider until you add it again. Other
        connections and communities won’t change.
      </p>
      <div className="discover-settings-actions">
        <Button type="button" variant="secondary" disabled={editor.busy} onClick={cancel}>
          Cancel
        </Button>
        <Button
          type="button"
          className="danger"
          disabled={editor.busy}
          onClick={() => submit({ action: "remove_provider", provider: id, connection_revision })}
        >
          Remove
        </Button>
      </div>
    </>
  );
}

function Summary(props: PanelProps) {
  const { provider, vault, check, children } = props;
  const reason = failureReason(provider, vault);
  return (
    <>
      <p>
        Testing, replacing or removing this connection won’t change your other providers. Saved keys are never shown.
      </p>
      <dl className="provider-summary">
        <dt>Status</dt>
        <dd role="status">{children}</dd>
        <dt>Provider</dt>
        <dd>{provider.name}</dd>
      </dl>
      {!check.busy && <CheckNotice check={check} reason={reason} />}
      <ConnectionActions {...props} needsEdit={!!reason} />
    </>
  );
}

function ConnectionActions({ provider, check, vault, close, change, needsEdit }: PanelProps & { needsEdit: boolean }) {
  const { busy } = check;
  const disabled = busy || !vault;
  return (
    <>
      <div className="discover-settings-actions">
        <Button
          type="button"
          variant="secondary"
          disabled={disabled || provider.key_needs_replacement}
          onClick={check.test}
        >
          Test connection
        </Button>
        <Button
          type="button"
          variant={needsEdit ? "primary" : "secondary"}
          disabled={disabled}
          onClick={() => change("Edit")}
        >
          Edit connection
        </Button>
        <Button type="button" variant="secondary" disabled={busy} onClick={close}>
          Close
        </Button>
      </div>
      <Button type="button" className="link" disabled={busy} onClick={() => change("Remove")}>
        Remove key
      </Button>
    </>
  );
}

function failureReason(provider: SearchProviderInfo, vault: boolean) {
  if (!vault) return "Ask the workshop operator to enable hosted search credentials.";
  if (provider.key_needs_replacement) return "Prism3D can’t read your saved key. Replace it to use this provider.";
  return provider.connection_error;
}

function CheckNotice({ check, reason }: { check: DialogProps["check"]; reason: string | null }) {
  const problem = reason ?? check.problem;
  return (
    <>
      {problem && <Banner>{problem}</Banner>}
      {check.result === "rate-limited" && <Banner>{requestLimit}</Banner>}
      {check.result === "verified" && <p role="status">Connection test passed.</p>}
    </>
  );
}

function useKeyDraft({ provider, saved, editor, submit }: FormProps) {
  const [key, setKey] = useState<string | null>(saved ? null : "");
  const replace = key !== null;
  const form = useRef<HTMLFormElement>(null);
  const api_key = key?.trim();
  const disabled = editor.busy || !api_key;

  useEffect(() => {
    form.current?.querySelector("input")?.focus();
  }, [replace]);

  function update(next: string | null) {
    editor.clear();
    setKey(next);
  }

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!disabled) submit({ action: "save_provider", provider: provider.id, api_key });
  }

  return { key, form, update, save, disabled };
}

function KeyForm(props: FormProps) {
  const { provider, saved, editor, cancel } = props;
  const { busy } = editor;
  const { key, form, update, save, disabled } = useKeyDraft(props);
  return (
    <form ref={form} className="discover-settings-form" onSubmit={save}>
      <p>Discover sends your search queries to {provider.name} only when you choose it. Usage charges may apply.</p>
      {key !== null ? (
        <>
          <Field
            label="API key"
            type="password"
            autoComplete="new-password"
            required
            disabled={busy}
            value={key}
            onChange={(event) => update(event.target.value)}
            hint="Prism3D tests the key before saving it. Keys are encrypted on the server and never shown again."
          />
          <ProviderLinks provider={provider} />
        </>
      ) : (
        <p>Your saved key will be kept unless a replacement passes the test.</p>
      )}
      {saved && <ReplaceKey busy={busy} replacing={key !== null} update={update} />}
      <div className="discover-settings-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={disabled}>
          {busy ? "Checking…" : "Test and save"}
        </Button>
      </div>
    </form>
  );
}

function ReplaceKey({
  busy,
  replacing,
  update,
}: {
  busy: boolean;
  replacing: boolean;
  update: (value: string | null) => void;
}) {
  return (
    <Button type="button" className="link" disabled={busy} onClick={() => update(replacing ? null : "")}>
      {replacing ? "Keep saved key" : "Replace key"}
    </Button>
  );
}

function ProviderLinks({ provider }: { provider: SearchProviderInfo }) {
  return (
    <div className="discover-settings-actions">
      {provider.key_url && (
        <a href={provider.key_url} target="_blank" rel="noreferrer">
          Get an API key
        </a>
      )}
      {provider.terms_url && (
        <a href={provider.terms_url} target="_blank" rel="noreferrer">
          Terms
        </a>
      )}
    </div>
  );
}
