import { Banner, Button, Field } from "../../ui";
import type { useConnection } from "./use-connection";

type Editor = ReturnType<typeof useConnection>;

export function ConnectionForm({ draft, editor }: { draft: NonNullable<Editor["draft"]>; editor: Editor }) {
  const { address, pending, reuseToken, feedback, change, cancel, run } = editor;
  const busy = pending !== null;
  return (
    <form
      className="ha-panel"
      onSubmit={(event) => {
        event.preventDefault();
        void run("save");
      }}
      noValidate
    >
      <Field
        label="Home Assistant URL"
        type="url"
        value={draft.url}
        placeholder="https://homeassistant.example"
        autoComplete="off"
        disabled={busy}
        onChange={(event) => change({ ...draft, url: event.target.value })}
      />
      <HttpConnectionWarning address={address} />
      <Field
        label="Access token"
        type="password"
        value={draft.token}
        autoComplete="new-password"
        disabled={busy}
        onChange={(event) => change({ ...draft, token: event.target.value })}
        hint={
          reuseToken
            ? "Leave blank to keep the saved token. It is not shown again."
            : "Enter a long-lived access token from Home Assistant. It is not shown again after saving."
        }
      />
      {feedback.error ? <Banner>{feedback.error}</Banner> : null}
      {feedback.success ? <p role="status">{feedback.success}</p> : null}
      <div className="actions">
        <Button type="button" variant="secondary" disabled={busy} onClick={() => void run("test")}>
          {pending === "test" ? "Testing…" : "Test connection"}
        </Button>
        <Button type="button" variant="secondary" disabled={busy} onClick={cancel}>
          Cancel
        </Button>
        <Button type="submit" disabled={busy}>
          {pending === "save" ? "Saving…" : "Save connection"}
        </Button>
      </div>
    </form>
  );
}

export function HttpConnectionWarning({ address }: { address: string | null }) {
  if (!address?.startsWith("http://")) return null;

  return (
    <p className="ha-connection-warning" role="alert">
      Warning: The Home Assistant access token travels unencrypted over HTTP. Use HTTP only on a trusted LAN. HTTPS is
      required across untrusted networks.
    </p>
  );
}
