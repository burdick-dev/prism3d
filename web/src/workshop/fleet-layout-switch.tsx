import { fleetLayouts } from "./data/fleet-preference";
import type { FleetDisplay } from "./data/use-fleet-display";
import "./fleet-layout-switch.css";

const choices = [
  { key: "cards", icon: "M2 2h4v4H2zM10 2h4v4h-4zM2 10h4v4H2zM10 10h4v4h-4z" },
  { key: "compact", icon: "M2 3h12M2 8h12M2 13h12" },
] as const;

export function FleetLayoutSwitch({ layout, ready, setLayout }: Pick<FleetDisplay, "layout" | "ready" | "setLayout">) {
  return (
    <fieldset className="fleet-layout-switch" aria-label="Fleet view">
      {choices.map(({ key, icon }) => (
        <button
          key={key}
          type="button"
          aria-pressed={ready && layout === key}
          onClick={(event) => {
            // Cards can remove the disclosure that had focus before a pointer click.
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
