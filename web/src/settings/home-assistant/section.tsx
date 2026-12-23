import { useContext, useEffect, useId, useRef } from "react";
import { DialogVisibility } from "../../dialog-visibility";
import { useHomeAssistantApp, useStandaloneFilament } from "../../filament/host";
import { Banner, Button } from "../../ui";
import { ScopeBadge, SettingsHeading } from "../heading";
import { ConnectionState } from "../saved-connection";
import { ConnectionForm } from "./connection-form";
import { SavedSettings } from "./saved-settings";
import { SensorBindings } from "./sensor-bindings";
import { useConnection } from "./use-connection";
import { useAppStatus } from "./use-saved-connection";
import "./home-assistant.css";

export function HomeAssistant({ admin }: { admin: boolean }) {
  const app = useHomeAssistantApp();
  return (
    <section className="settings-card ha-settings" aria-label="Home Assistant">
      {app ? <AppConnection admin={admin} /> : <ManualConnection />}
    </section>
  );
}

function AppConnection({ admin }: { admin: boolean }) {
  const status = useAppStatus(useContext(DialogVisibility));
  return (
    <>
      <SettingsHeading title="Home Assistant" scope="Workshop" />
      <div className="ha-app-status" role="status">
        <ConnectionState status={status} automatic />
        {status.state === "disconnected" && (
          <p>Your inventory keeps working. Climate and dryer meter readings come back when Home Assistant answers.</p>
        )}
        {status.state === "not_connected" && (
          <p>
            {admin
              ? "Check the Filament App configuration in Home Assistant. There is nothing to enter here."
              : "Ask a Home Assistant administrator to check the Filament App configuration. There is nothing to enter here."}
          </p>
        )}
      </div>
      <p className="ha-identity">
        {admin
          ? "Home Assistant manages sign-in. Home Assistant administrators are Filament Admins; other authorized users are Members."
          : "Home Assistant manages sign-in. You are a Member here. A Home Assistant administrator decides who can open Filament."}
      </p>
      {admin && (
        <SensorBindings connection={{ canAdd: status.state === "connected", testing: status.state === "checking" }} />
      )}
    </>
  );
}

function ManualConnection() {
  const standalone = useStandaloneFilament();
  const editor = useConnection();
  const { completed, editing, visible } = editor;
  const savedUrl = editing ? null : editor.savedUrl;
  const heading = useRef<HTMLHeadingElement>(null);
  const statusId = useId();
  useEffect(() => {
    if (completed && visible) heading.current?.focus();
  }, [completed, visible]);

  return (
    <>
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
            : standalone
              ? "Connect Home Assistant to show climate and dryer meter readings in Filament places."
              : "Connect Home Assistant to find workshop sensors."}
        </p>
      </header>
      <ConnectionBody editor={editor} savedUrl={savedUrl} statusId={statusId} />
    </>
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
      <Banner code="read_failed">{editor.readError}</Banner>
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
  const message = [error?.message, staleStatus].filter(Boolean).join(" ");
  if (message) return <Banner code={error?.code ?? "read_failed"}>{message}</Banner>;
  return completed ? <p role="status">Connection {completed}.</p> : null;
}
