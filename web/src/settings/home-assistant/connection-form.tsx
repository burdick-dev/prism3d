import type { ReactNode } from "react";
import { Button, Field } from "../../ui";
import { SavedSecret } from "../saved-connection";
import type { useConnection } from "./use-connection";

type Editor = ReturnType<typeof useConnection>;

export function ConnectionForm({ editor, notice }: { editor: Editor; notice: ReactNode }) {
  const { address, draft, editing, pending, change, cancel, save } = editor;
  const busy = pending !== null;
  return (
    <form
      className="ha-connection-form"
      onSubmit={(event) => {
        event.preventDefault();
        save();
      }}
      noValidate
    >
      <Field
        label="Home Assistant URL"
        type="url"
        value={draft.url}
        placeholder="https://homeassistant.example"
        autoComplete="off"
        autoFocus={editing}
        disabled={busy}
        onChange={(event) => change({ ...draft, url: event.target.value })}
      />
      {address?.startsWith("http://") ? <HttpConnectionWarning /> : null}
      <TokenField editor={editor} />
      {notice}
      <div className="actions">
        {editing ? (
          <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
            Cancel
          </Button>
        ) : null}
        <Button type="submit" disabled={busy}>
          {busy ? "Checking…" : "Test and save"}
        </Button>
      </div>
    </form>
  );
}

function TokenField({ editor: { canKeep, draft, pending, change } }: { editor: Editor }) {
  const disabled = pending !== null;
  return (
    <div className="ha-token-row">
      {!canKeep || draft.replacing ? (
        <Field
          label={canKeep ? "New access token" : "Access token"}
          type="password"
          value={draft.token}
          autoComplete="new-password"
          placeholder={canKeep ? "Paste the new long-lived token" : undefined}
          disabled={disabled}
          onChange={(event) => change({ ...draft, token: event.target.value })}
          hint={
            canKeep
              ? undefined
              : "Enter a long-lived access token from Home Assistant. It is not shown again after saving."
          }
        />
      ) : (
        <span className="ha-secret-label">Access token</span>
      )}
      {canKeep ? (
        <SavedSecret
          kind="token"
          replacing={draft.replacing}
          disabled={disabled}
          onToggle={() => change({ ...draft, token: "", replacing: !draft.replacing })}
        />
      ) : null}
    </div>
  );
}

function HttpConnectionWarning() {
  return (
    <p className="ha-connection-warning" role="alert" data-error="unencrypted_http">
      Warning: The Home Assistant access token travels unencrypted over HTTP. Use HTTP only on a trusted LAN. HTTPS is
      required across untrusted networks.
    </p>
  );
}
