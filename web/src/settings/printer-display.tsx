import { useId, useRef, useState } from "react";
import { Banner, Button } from "../ui";
import {
  type FleetLayout,
  type FleetPreference,
  fleetLayouts,
  saveFleetPreference,
  useFleetPreference,
} from "../workshop/data/fleet-preference";
import { useSectionAvailability } from "./availability";
import { SettingsHeading } from "./heading";
import { SettingsDialog } from "./settings-dialog";
import "./printer-display.css";

const help =
  "The view a new visit to Printers starts in. Cards and Compact are always available on Printers, and switching there never changes this default.";
const choices = ["cards", "compact"] as const;

export function PrinterDisplaySettings() {
  const preference = useFleetPreference();
  const heading = useId();
  useSectionAvailability("fleetDisplay", preference.data === null);
  if (preference.data === null) return null;

  return (
    <section className="settings-card fleet-display-settings" aria-labelledby={heading}>
      <SettingsHeading title="Fleet display" scope="Your profile" id={heading} />
      {preference.data ? (
        <DefaultView current={preference.data} refreshing={preference.isFetching} reload={preference.refetch} />
      ) : preference.isError ? (
        <>
          <Banner>Could not read the default view.</Banner>
          <Button
            type="button"
            variant="secondary"
            disabled={preference.isFetching}
            onClick={() => void preference.refetch()}
          >
            Try again
          </Button>
        </>
      ) : (
        <p role="status">Loading the default view…</p>
      )}
    </section>
  );
}

function DefaultView({
  current,
  refreshing,
  reload,
}: {
  current: FleetPreference;
  refreshing: boolean;
  reload: () => Promise<unknown>;
}) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [profileChanged, setProfileChanged] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  const description = useId();

  function close() {
    setOpen(false);
    setFailed(false);
  }

  async function choose(next: FleetLayout) {
    if (next === current.layout) return close();
    setBusy(true);
    setFailed(false);
    try {
      const result = await saveFleetPreference({ ...current, layout: next });
      if (result === "profile-changed") {
        await reload();
        setProfileChanged(true);
      }
      close();
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <div className="fleet-default-row">
        <span>Default view</span>
        <button
          ref={trigger}
          type="button"
          className="fleet-default-trigger"
          aria-haspopup="dialog"
          aria-label={`Default view: ${fleetLayouts[current.layout]}`}
          aria-describedby={description}
          disabled={busy || refreshing}
          onClick={() => {
            setProfileChanged(false);
            setOpen(true);
          }}
        >
          {fleetLayouts[current.layout]}
          <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
            <path d="m4 6 4 4 4-4" />
          </svg>
        </button>
      </div>
      <p className="hint fleet-default-help" id={description}>
        {help}
      </p>
      {profileChanged ? <Banner>Your signed-in profile changed. Review the default view and try again.</Banner> : null}
      {open ? (
        <DefaultViewDialog
          busy={busy}
          failed={failed}
          close={close}
          choose={choose}
          fallbackFocus={() => trigger.current}
        />
      ) : null}
    </>
  );
}

function DefaultViewDialog({
  busy,
  failed,
  close,
  choose,
  fallbackFocus,
}: {
  busy: boolean;
  failed: boolean;
  close: () => void;
  choose: (layout: FleetLayout) => Promise<void>;
  fallbackFocus: () => HTMLButtonElement | null;
}) {
  return (
    <SettingsDialog
      className="fleet-default-dialog"
      heading="Default view"
      busy={busy}
      onCancel={close}
      fallbackFocus={fallbackFocus}
    >
      <p>
        Choose the view a new visit starts in. Cards and Compact are always available on Printers, and switching there
        won’t change this default.
      </p>
      {failed ? <Banner>Could not save the default view. Try again.</Banner> : null}
      <div className="fleet-default-options">
        {choices.map((layout) => (
          <button key={layout} type="button" disabled={busy} onClick={() => void choose(layout)}>
            {fleetLayouts[layout]}
          </button>
        ))}
      </div>
      <Button type="button" variant="secondary" className="fleet-default-cancel" disabled={busy} onClick={close}>
        Cancel
      </Button>
    </SettingsDialog>
  );
}
