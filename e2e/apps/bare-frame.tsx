import type { ReactNode } from "react";

// Test-only replacement for the layout slot, not for the routed app.
export function Shell({ children }: { children: ReactNode }) {
  return <main>{children}</main>;
}
