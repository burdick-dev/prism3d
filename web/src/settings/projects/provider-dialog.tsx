import { type FormEvent, type ReactNode, useEffect, useRef, useState } from "react";
import type { SearchProviderInfo, SettingsAction } from "../../projects/data/api";
import { Banner, Button, Field } from "../../ui";
import { SettingsDialog } from "../settings-dialog";
import type { useEditor } from "./use-editor";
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

export function ProviderDialog(props: DialogProps) {
  const { provider, saved, editor, check, close, fallbackFocus } = props;
  const [mode, setMode] = useState<Mode>(saved ? "Manage" : "Add");
  const { busy, feedback, clear } = editor;

  function cancel() {
    clear();
    close();
  }

  async function submit(action: SettingsAction) {
    if (await editor.save(action)) {
      check.reset();
      close();
    }
  }

  return (
    <SettingsDialog
      className="provider-dialog"
      heading={`${mode} ${provider.name}`}
      busy={busy || check.busy}
      onCancel={cancel}
      fallbackFocus={fallbackFocus}
    >
      {mode === "Manage" ? (
        <Summary {...props} change={setMode} />
      ) : mode === "Remove" ? (
        <>
          <p>
            Remove the {provider.name} key from your profile? Discover won’t use this provider until you add it again.
            Other connections and communities won’t change.
          </p>
          <div className="discover-settings-actions">
            <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
              Cancel
            </Button>
            <Button
              type="button"
              className="danger"
              disabled={busy}
              onClick={() => void submit({ action: "remove_provider", provider: provider.id })}
            >
              Remove
            </Button>
          </div>
        </>
      ) : (
        <KeyForm provider={provider} saved={saved} editor={editor} cancel={cancel} submit={submit} />
      )}
      {feedback?.kind === "provider-error" && <Banner>{feedback.message}</Banner>}
    </SettingsDialog>
  );
}

function Summary({ provider, vault, check, close, change, children }: DialogProps & { change: (mode: Mode) => void }) {
  const { busy } = check;
  const reason = failureReason(provider, vault, check.result?.passed === false);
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
      {!busy && reason && <Banner>{reason}</Banner>}
      <div className="discover-settings-actions">
        <Button
          type="button"
          variant="secondary"
          disabled={busy || !vault || provider.key_needs_replacement}
          onClick={check.test}
        >
          Test connection
        </Button>
        <Button
          type="button"
          variant={reason ? "primary" : "secondary"}
          disabled={busy || !vault}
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

function failureReason(provider: SearchProviderInfo, vault: boolean, failed: boolean) {
  if (!vault) return "Ask the workshop operator to enable hosted search credentials.";
  if (provider.key_needs_replacement) return "Prism3D can’t read your saved key. Replace it to use this provider.";
  if (failed) return `Could not verify the saved key with ${provider.name}. Try again or edit the connection.`;
}

type FormProps = Pick<DialogProps, "provider" | "saved" | "editor"> & {
  cancel: () => void;
  submit: (action: SettingsAction) => void;
};

function KeyForm({ provider, saved, editor, cancel, submit }: FormProps) {
  const [replace, setReplace] = useState(!saved);
  const [key, setKey] = useState("");
  const { busy, clear } = editor;
  const form = useRef<HTMLFormElement>(null);

  useEffect(() => {
    if (replace) form.current?.querySelector("input")?.focus();
  }, [replace]);

  function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!busy && replace && key.trim()) {
      submit({ action: "save_provider", provider: provider.id, api_key: key.trim() });
    }
  }

  return (
    <form ref={form} className="discover-settings-form" onSubmit={save}>
      <p>Discover sends your search queries to {provider.name} only when you choose it. Usage charges may apply.</p>
      {replace ? (
        <>
          <Field
            label="API key"
            type="password"
            autoComplete="new-password"
            required
            disabled={busy}
            value={key}
            onChange={(event) => {
              clear();
              setKey(event.target.value);
            }}
            hint="Prism3D tests the key before saving it. Keys are encrypted on the server and never shown again."
          />
          <ProviderLinks provider={provider} />
        </>
      ) : (
        <p>Your saved key will be kept unless a replacement passes the test.</p>
      )}
      {saved && (
        <Button
          type="button"
          className="link"
          disabled={busy}
          onClick={() => {
            setKey("");
            clear();
            setReplace(!replace);
          }}
        >
          {replace ? "Keep saved key" : "Replace key"}
        </Button>
      )}
      <div className="discover-settings-actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={busy || !key.trim()}>
          {busy ? "Checking…" : "Test and save"}
        </Button>
      </div>
    </form>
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
