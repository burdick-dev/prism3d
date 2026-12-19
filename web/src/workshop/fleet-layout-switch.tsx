import { fleetLayouts } from "./data/fleet-preference";
import type { FleetDisplay } from "./data/use-fleet-display";
import "./fleet-layout-switch.css";

const choices = [
  { key: "cards", icon: "M2 2h4v4H2zM10 2h4v4h-4zM2 10h4v4H2zM10 10h4v4h-4z" },
  { key: "compact", icon: "M2 3h12M2 8h12M2 13h12" },
  { key: "cameras", icon: "M2 5h3l1-2h4l1 2h3v8H2zM10 9a2 2 0 1 0-4 0 2 2 0 0 0 4 0z" },
] as const;

export function FleetLayoutSwitch({ layout, setLayout }: Pick<FleetDisplay, "layout" | "setLayout">) {
  return (
    <fieldset className="fleet-layout-switch" data-layout={layout} aria-label="Fleet view">
      {choices.map(({ key, icon }) => (
        <button
          key={key}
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
