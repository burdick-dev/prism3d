import { IconAction } from "./icon-action";

/** The card and the camera show the same bulb and the same confirmed light state. */
export function LightAction({
  on,
  name,
  onToggle,
  disabled,
  camera = false,
}: {
  on: boolean;
  name: string;
  onToggle: () => void;
  disabled?: boolean;
  camera?: boolean;
}) {
  return (
    <IconAction
      className={camera ? "camera-light" : "card-icon-button"}
      role={camera ? undefined : "switch"}
      aria-label={name}
      aria-checked={camera ? undefined : on}
      aria-pressed={camera ? on : undefined}
      hint={on ? "Turn light off" : "Turn light on"}
      disabled={disabled}
      onClick={onToggle}
    >
      <svg
        aria-hidden="true"
        width="22"
        height="22"
        viewBox="0 0 16 16"
        fill="none"
        stroke="currentColor"
        strokeWidth="1.2"
        strokeLinecap="round"
        strokeLinejoin="round"
      >
        <path d="M5.5 10.5a4 4 0 1 1 5 0V12h-5z" fill={on ? "var(--light-on)" : "none"} />
        <path d="M6 14h4" />
        {on ? <path d="M8 .65v.7M1.7 2.9l.85.65m10.9 0 .85-.65M.75 7h.85m12.8 0h.85" /> : null}
      </svg>
    </IconAction>
  );
}
