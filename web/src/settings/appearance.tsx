import { useId, useState } from "react";
import { readAppearance, saveAppearance } from "../appearance";
import { SettingsHeading } from "./heading";
import "./appearance.css";

const choices = [
  {
    label: "Light",
    value: "light",
    icon: "M8 1v2m0 10v2M1 8h2m10 0h2M3 3l1.4 1.4m7.2 7.2L13 13M3 13l1.4-1.4m7.2-7.2L13 3M11 8a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z",
  },
  { label: "Dark", value: "dark", icon: "M14 9.4A6 6 0 0 1 6.6 2 6 6 0 1 0 14 9.4Z" },
  { label: "System", value: "system", icon: "M2 2.5h12v8.5H2zM8 11v2.5m-3 0h6" },
] as const;

export function Appearance() {
  const [appearance, setAppearance] = useState(readAppearance);
  const heading = useId();
  const field = useId();
  const help = useId();

  return (
    <section className="settings-card appearance-settings" aria-labelledby={heading}>
      <SettingsHeading title="Appearance" scope="This browser" id={heading} />
      <div className="appearance">
        <p className="settings-sr-only" id={field}>
          Theme
        </p>
        <div role="radiogroup" aria-labelledby={field} aria-describedby={help} className="appearance-picker">
          {choices.map(({ label, value, icon }) => (
            <label key={value}>
              <input
                type="radio"
                name={field}
                checked={appearance === value}
                onChange={() => setAppearance(saveAppearance(value))}
              />
              <span>
                <svg viewBox="0 0 16 16" aria-hidden="true">
                  <path d={icon} />
                </svg>
                {label}
              </span>
            </label>
          ))}
        </div>
        <p className="appearance-help" id={help}>
          System follows your device. This choice is saved in this browser.
        </p>
      </div>
    </section>
  );
}
