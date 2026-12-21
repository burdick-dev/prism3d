import { render as mount, type RenderOptions } from "@testing-library/react";
import type { ReactNode } from "react";
import { AccessContext } from "../access";

export * from "@testing-library/react";

/** Management workflows require a real role context. Guest and Member tests
 * render the access boundary or supply their own narrower context. */
export function render(children: ReactNode, options?: RenderOptions) {
  return mount(children, {
    wrapper: ({ children }) => (
      <AccessContext value={{ role: "admin", profile: "ada", version: 0 }}>{children}</AccessContext>
    ),
    ...options,
  });
}
