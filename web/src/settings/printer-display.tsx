import { useEffect, useId, useRef, useState } from "react";
import { Banner, Button } from "../ui";
import { useSectionAvailability } from "./availability";
import { SettingsHeading } from "./heading";
import {
  type FleetLayout,
  type FleetPreference,
  fleetLayouts,
  saveFleetPreference,
  useFleetPreference,
} from "./legacy-printers/fleet-preference";
import { SettingsDialog } from "./settings-dialog";
import "./printer-display.css";

const help =
  "The view a new visit to Printers starts in. Cards, Compact and Cameras are always available on Printers, and switching there never changes this default.";
const choices = Object.keys(fleetLayouts) as FleetLayout[];

export function PrinterDisplaySettings() {
  const preference = useFleetPreference();
  const { refetch } = preference;
  const heading = useId();
  useEffect(() => {
    function refresh() {
      void refetch({ cancelRefetch: false });
    }

    // The workshop cookie can change on another tab while this Settings screen is still mounted.
    window.addEventListener("focus", refresh);
    return () => window.removeEventListener("focus", refresh);
  }, [refetch]);
  useSectionAvailability("fleetDisplay", preference.data === null);
  if (preference.data === null) return null;

  return (
    <section className="settings-card fleet-display-settings" aria-labelledby={heading}>
      <SettingsHeading title="Fleet display" scope="Your profile" id={heading} />
      {preference.isError ? (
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
      ) : preference.data ? (
        <DefaultView current={preference.data} refreshing={preference.isFetching} reload={refetch} />
      ) : (
        <p role="status">Loading the default view…</p>
      )}
    </section>
  );
}

type ReloadPreference = () => Promise<{ data: FleetPreference | null | undefined; isError: boolean }>;

function useDefaultViewChooser(current: FleetPreference, reload: ReloadPreference) {
  const [opened, setOpened] = useState<FleetPreference | null>(null);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState(false);
  const [profileChanged, setProfileChanged] = useState(false);

  function open() {
    setProfileChanged(false);
    setOpened(current);
  }

  function close() {
    setOpened(null);
    setFailed(false);
  }

  async function choose(next: FleetLayout) {
    if (!opened) return;
    setBusy(true);
    setFailed(false);
    try {
      const result = next === opened.layout ? "unchanged" : await saveFleetPreference({ ...opened, layout: next });
      if (result !== "saved") {
        const refreshed = await reload();
        // The settings card shows a retry instead of displaying stale data after a failed read.
        if (refreshed.isError) return;
        setProfileChanged(refreshed.data?.profileScope !== opened.profileScope);
      }
      close();
    } catch {
      setFailed(true);
    } finally {
      setBusy(false);
    }
  }

  return { open, close, choose, opened: opened !== null, busy, failed, profileChanged };
}

function DefaultView({
  current,
  refreshing,
  reload,
}: {
  current: FleetPreference;
  refreshing: boolean;
  reload: ReloadPreference;
}) {
  const { open, close, choose, opened, busy, failed, profileChanged } = useDefaultViewChooser(current, reload);
  const trigger = useRef<HTMLButtonElement>(null);
  const description = useId();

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
          onClick={open}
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
      {opened ? (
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
        Choose the view a new visit starts in. Cards, Compact and Cameras are always available on Printers, and
        switching there won’t change this default.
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
