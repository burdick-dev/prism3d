import type { RefObject } from "react";
import { printerCount } from "./data/fleet";
import { fleetLayouts } from "./data/fleet-preference";
import type { FleetDisplay } from "./data/use-fleet-display";
import "./fleet-layout-switch.css";

const choices = [
  { key: "cards", icon: "M2 2h4v4H2zM10 2h4v4h-4zM2 10h4v4H2zM10 10h4v4h-4z" },
  { key: "compact", icon: "M2 3h12M2 8h12M2 13h12" },
  { key: "cameras", icon: "M2 5h3l1-2h4l1 2h3v8H2zM10 9a2 2 0 1 0-4 0 2 2 0 0 0 4 0z" },
] as const;

type SwitchProps = Pick<FleetDisplay, "layout" | "setLayout"> & { camerasButton: RefObject<HTMLButtonElement | null> };

export function FleetResultLine({
  shown,
  hidden,
  searching,
  ...selector
}: SwitchProps & { shown: number | null; hidden: number; searching: boolean }) {
  return (
    <div className="fleet-result-line">
      {shown != null && <FleetResultCount shown={shown} searching={searching} hidden={hidden} />}
      <FleetLayoutSwitch {...selector} />
    </div>
  );
}

function FleetResultCount({ shown, searching, hidden }: { shown: number; searching: boolean; hidden: number }) {
  if (hidden) {
    return (
      <div className="fleet-results">
        <h2 aria-live="polite">{`${shown} of ${printerCount(shown + hidden)} · ${hidden} without a camera hidden`}</h2>
      </div>
    );
  }
  const emptySearch = shown === 0 && searching;
  return (
    <div className={emptySearch ? "fleet-results empty" : "fleet-results"}>
      <h2 aria-live="polite">
        {emptySearch ? "No matching printers" : `${printerCount(shown)}${searching ? " found" : ""}`}
      </h2>
      {emptySearch && <p>Try another printer name or model.</p>}
    </div>
  );
}

function FleetLayoutSwitch({ layout, setLayout, camerasButton }: SwitchProps) {
  return (
    <fieldset className="fleet-layout-switch" data-layout={layout} aria-label="Fleet view">
      {choices.map(({ key, icon }) => (
        <button
          key={key}
          ref={key === "cameras" ? camerasButton : undefined}
          type="button"
          aria-pressed={layout === key}
          onClick={(event) => {
            // A layout change can hide a reading that had focus before a pointer click.
            event.currentTarget.focus({ preventScroll: true });
            setLayout(key);
          }}
        >
          <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
            <path d={icon} />
          </svg>
          {fleetLayouts[key]}
        </button>
      ))}
    </fieldset>
  );
}
