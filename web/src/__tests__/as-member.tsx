import { render as mount, type RenderOptions } from "@testing-library/react";
import type { ReactNode } from "react";
import { AccessContext } from "../access";

export * from "@testing-library/react";

export function render(children: ReactNode, options?: RenderOptions) {
  return mount(children, {
    wrapper: ({ children }) => (
      <AccessContext value={{ role: "member", profile: "grace", version: 0, printer_ids: null }}>
        {children}
      </AccessContext>
    ),
    ...options,
  });
}
