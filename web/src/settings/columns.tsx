import { type ReactNode, useRef } from "react";
import { useMasonry } from "../masonry";

/** Change layoutKey when a card is added or removed so the new set is measured. */
export function SettingsColumns({ children, layoutKey = "" }: { children: ReactNode; layoutKey?: string }) {
  const grid = useRef<HTMLDivElement>(null);
  useMasonry(grid, layoutKey);
  return (
    <div ref={grid} className="settings-columns">
      {children}
    </div>
  );
}
