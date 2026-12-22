import { IconAction } from "./icon-action";
import { BulbGlyph } from "./printer-glyph";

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
  disabled?: boolean | undefined;
  camera?: boolean;
}) {
  const button = camera
    ? { className: "camera-light", "aria-pressed": on }
    : { className: "card-icon-button", role: "switch" as const, "aria-checked": on };
  return (
    <IconAction
      {...button}
      aria-label={name}
      hint={on ? "Turn light off" : "Turn light on"}
      disabled={disabled}
      onClick={onToggle}
    >
      <BulbGlyph on={on} />
    </IconAction>
  );
}
