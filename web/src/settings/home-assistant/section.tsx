import { type ReactNode, useEffect, useId, useRef } from "react";
import { Banner, Button } from "../../ui";
import { ScopeBadge } from "../heading";
import { ConnectionForm } from "./connection-form";
import { SavedSettings } from "./saved-settings";
import { useConnection } from "./use-connection";
import "./home-assistant.css";

export function HomeAssistant() {
  const editor = useConnection();
  const { completed, editing, readError, saved, savedUrl, visible } = editor;
  const heading = useRef<HTMLHeadingElement>(null);
  const statusId = useId();
  useEffect(() => {
    if (completed && visible) heading.current?.focus();
  }, [completed, visible]);

  return (
    <section className="settings-card ha-settings" aria-label="Home Assistant">
      <header className="section-head">
        <div className="settings-heading-row">
          <h2 ref={heading} tabIndex={-1} aria-describedby={!editing && savedUrl ? statusId : undefined}>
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
      {saved ? (
        <ConnectionBody editor={editor} savedUrl={editing ? null : savedUrl} statusId={statusId} />
      ) : readError ? (
        <div className="ha-panel">
          <Banner>{readError}</Banner>
          <Button
            type="button"
            variant="secondary"
            disabled={editor.pending !== null}
            onClick={() => void editor.refresh()}
          >
            Retry
          </Button>
        </div>
      ) : (
        <p className="quiet" role="status">
          Loading Home Assistant settings…
        </p>
      )}
    </section>
  );
}

type Editor = ReturnType<typeof useConnection>;

function ConnectionBody({ editor, savedUrl, statusId }: { editor: Editor; savedUrl: string | null; statusId: string }) {
  const { completed, error, readError } = editor;
  let notice: ReactNode;
  if (error || readError) {
    notice = (
      <Banner>
        {error}
        {error && readError ? " " : null}
        {readError ? `${readError} The status may be out of date.` : null}
      </Banner>
    );
  } else if (completed) {
    notice = <p role="status">Connection {completed}.</p>;
  }
  return savedUrl ? (
    <SavedSettings key={savedUrl} url={savedUrl} editor={editor} notice={notice} statusId={statusId} />
  ) : (
    <ConnectionForm editor={editor} notice={notice} />
  );
}
