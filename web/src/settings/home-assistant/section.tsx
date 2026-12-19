import { Banner, Button } from "../../ui";
import { SettingsHeading } from "../heading";
import { type Connection, readConnection } from "./api";
import { ConnectionForm, HttpConnectionWarning } from "./connection-form";
import { SensorBindings } from "./sensor-bindings";
import { useConnection } from "./use-connection";
import { useResource } from "./use-resource";
import "./home-assistant.css";

export function HomeAssistant() {
  const { result, retry } = useResource(readConnection);
  return (
    <section className="settings-card ha-settings" aria-label="Home Assistant">
      <SettingsHeading title="Home Assistant" scope="Workshop">
        Connect Home Assistant to find workshop sensors.
      </SettingsHeading>
      {result === null ? (
        <p className="quiet" role="status">
          Loading Home Assistant settings…
        </p>
      ) : result.ok ? (
        <ConnectionSettings initial={result.data} />
      ) : (
        <div className="ha-panel">
          <Banner>{result.error}</Banner>
          <Button type="button" variant="secondary" onClick={retry}>
            Retry
          </Button>
        </div>
      )}
    </section>
  );
}

function ConnectionSettings({ initial }: { initial: Connection }) {
  const editor = useConnection(initial);
  const { savedUrl, canBrowse, draft, pending } = editor;
  if (draft) return <ConnectionForm draft={draft} editor={editor} />;

  return (
    <>
      <ConnectionSummary editor={editor} />
      {savedUrl ? <SensorBindings key={savedUrl} canAdd={canBrowse} testing={pending !== null} /> : null}
    </>
  );
}

const connectionStatus = { untested: "Connection saved", connected: "Connected", failed: "Test failed" };

function ConnectionSummary({ editor }: { editor: ReturnType<typeof useConnection> }) {
  const { savedUrl, check, edit, pending, feedback, run } = editor;
  return (
    <div className="ha-panel">
      {savedUrl ? (
        <>
          <div className="ha-row">
            <span>Home Assistant connection</span>
            <span className={check === "connected" ? "ha-connected" : undefined}>{connectionStatus[check]}</span>
          </div>
          <dl className="ha-details">
            <dt>Home Assistant URL</dt>
            <dd>{savedUrl}</dd>
            <dt>Access token</dt>
            <dd>Token saved · not shown again</dd>
          </dl>
          <HttpConnectionWarning address={savedUrl} />
        </>
      ) : (
        <p>Not connected</p>
      )}
      {feedback.error ? <Banner>{feedback.error}</Banner> : null}
      {feedback.success ? <p role="status">{feedback.success}</p> : null}
      <div className="actions">
        {savedUrl ? (
          <Button type="button" variant="secondary" disabled={pending !== null} onClick={() => void run("test")}>
            {pending === "test" ? "Testing…" : "Test connection"}
          </Button>
        ) : null}
        <Button type="button" variant={savedUrl ? "secondary" : "primary"} disabled={pending !== null} onClick={edit}>
          {savedUrl ? "Edit connection" : "Connect Home Assistant"}
        </Button>
      </div>
    </div>
  );
}
