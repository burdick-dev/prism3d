import { useEffect, useId, useRef } from "react";
import { Banner, Button } from "../../ui";
import { ScopeBadge } from "../heading";
import { ConnectionForm } from "./connection-form";
import { SavedSettings } from "./saved-settings";
import { SensorBindings } from "./sensor-bindings";
import { useConnection } from "./use-connection";
import "./home-assistant.css";

export function HomeAssistant() {
  const editor = useConnection();
  const { completed, editing, visible } = editor;
  const savedUrl = editing ? null : editor.savedUrl;
  const heading = useRef<HTMLHeadingElement>(null);
  const statusId = useId();
  useEffect(() => {
    if (completed && visible) heading.current?.focus();
  }, [completed, visible]);

  return (
    <section className="settings-card ha-settings" aria-label="Home Assistant">
      <header className="section-head">
        <div className="settings-heading-row">
          <h2 ref={heading} tabIndex={-1} aria-describedby={savedUrl ? statusId : undefined}>
            {editing ? "Edit Home Assistant connection" : "Home Assistant"}
          </h2>
          <ScopeBadge scope="Workshop" />
        </div>
        <p>
          {editing
            ? "Change the address or replace the token. The saved connection stays in use until the new one passes its test."
            : "Connect Home Assistant to find workshop sensors."}
        </p>
      </header>
      <ConnectionBody editor={editor} savedUrl={savedUrl} statusId={statusId} />
    </section>
  );
}

type Editor = ReturnType<typeof useConnection>;

function ConnectionBody({ editor, savedUrl, statusId }: { editor: Editor; savedUrl: string | null; statusId: string }) {
  if (!editor.saved) return <ConnectionRead editor={editor} />;
  const notice = connectionNotice(editor);
  return savedUrl ? (
    <SavedSettings key={savedUrl} url={savedUrl} editor={editor} notice={notice} statusId={statusId} />
  ) : (
    <>
      <ConnectionForm editor={editor} notice={notice} />
      {!editor.editing ? <SensorBindings connection={null} /> : null}
    </>
  );
}

function ConnectionRead({ editor }: { editor: Editor }) {
  if (!editor.readError) {
    return (
      <p className="quiet" role="status">
        Loading Home Assistant settings…
      </p>
    );
  }
  return (
    <div className="ha-panel">
      <Banner>{editor.readError}</Banner>
      <Button
        type="button"
        variant="secondary"
        disabled={editor.pending !== null}
        onClick={() => void editor.refresh()}
      >
        Retry
      </Button>
    </div>
  );
}

function connectionNotice({ completed, error, readError }: Editor) {
  const staleStatus = readError && `${readError} The status may be out of date.`;
  const message = [error, staleStatus].filter(Boolean).join(" ");
  if (message) return <Banner>{message}</Banner>;
  return completed ? <p role="status">Connection {completed}.</p> : null;
}
