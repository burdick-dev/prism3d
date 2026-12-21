import { type ReactNode, useCallback, useState } from "react";
import { Panel } from "./panel";
import "./connection-pill.css";

export function ConnectionPill({
  label,
  title,
  state,
  children,
}: {
  label: ReactNode;
  title: string;
  state?: "fallback" | "fresh" | "stale";
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  const close = useCallback(() => setOpen(false), []);
  return (
    <div className="tile-anchor connection-anchor">
      <button
        type="button"
        className="connection-pill"
        data-state={state}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        {label}
      </button>
      {open && (
        <Panel title={title} onClose={close}>
          {() => children}
        </Panel>
      )}
    </div>
  );
}
