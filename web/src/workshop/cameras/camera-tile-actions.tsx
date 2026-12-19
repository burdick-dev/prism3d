import type { ReactNode } from "react";

const paths = {
  float: "M2 3h12v10H2zM8 8h4v3H8z",
  full: "M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10",
  card: "M2.5 2.5h4v4h-4zM9.5 2.5h4v4h-4zM2.5 9.5h4v4h-4zM9.5 9.5h4v4h-4z",
  collapse: "m3 10 5-5 5 5",
  reopen: "m3 6 5 5 5-5",
};

export function CameraTileAction({
  icon,
  label,
  onClick,
  focusTarget,
  pressed,
  disabled,
}: {
  icon: keyof typeof paths;
  label: string;
  onClick: () => void;
  focusTarget?: string;
  pressed?: boolean;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      className="camera-tile-action"
      data-camera-focus={focusTarget}
      aria-label={label}
      aria-pressed={pressed}
      disabled={disabled}
      title={label}
      onClick={onClick}
    >
      <span>
        <svg viewBox="0 0 16 16" aria-hidden="true" focusable="false">
          <path d={paths[icon]} />
        </svg>
      </span>
    </button>
  );
}

export function CameraTileActions({ children }: { children: ReactNode }) {
  return <div className="camera-tile-actions">{children}</div>;
}
