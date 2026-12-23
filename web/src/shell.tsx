import { createElement, type ReactNode } from "react";
import type { Product } from "../../host/web/src/frame/frame";
import "../../host/web/src/frame/frame";
import { useAccess } from "./access";

type Props = { current: string | null; children: ReactNode; product?: Product };

/** Bridge for screens that stay in React until their owning apps move to Lit (#558). */
export function Shell({ current, children, product = "prism3d" }: Props) {
  const { role } = useAccess();
  return createElement(
    "prism3d-frame",
    { current, product, "access-role": current === null ? null : role },
    <main>{children}</main>,
  );
}
