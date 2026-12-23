import { fireEvent } from "@testing-library/dom";
import { fixture } from "../../../settings/__tests__/fixture";
import type { Connection, Printer } from "../../../settings/prusa-api";
import { element } from "../connected-account";

export const path = "/api/connected-accounts/prusa";
export const connection = {
  id: "67156da3-620e-499c-889b-8359d95ddd16",
  revision: "1896056c-abd2-4660-9835-8a297c78f4b4",
  name: "Home Prusa",
  status: "connected",
  checked_at: "2025-01-01T12:00:00Z",
  prusa_connect_verified: true,
  printables_verified: false,
} satisfies Connection;
export const target = { id: connection.id, revision: connection.revision };
export const printer: Printer = {
  id: "one",
  organization_id: null,
  name: "XL",
  model: "XL",
  online: true,
  state: "Idle",
};

export const accounts = (connections: Connection[], enabled = true) => Response.json({ enabled, connections });
export const saved = () => accounts([connection]);
export const discovery = (printers: readonly unknown[], truncated = false) => Response.json({ printers, truncated });
export const returned = (id: string) =>
  new URL(`https://fixture.invalid/settings?category=general&prusa=connected&prusa_id=${id}#connected-accounts`);
export const mount = (routes: Parameters<typeof fixture>[2], input?: Parameters<typeof fixture>[3]) =>
  fixture("printers-connected-account", element, routes, input);
type View = ReturnType<typeof mount>;

export async function click(view: View, name: string) {
  fireEvent.click(await view.screen.findByRole("button", { name }));
}

export async function submit(view: View, name: string) {
  const form = (await view.screen.findByRole("button", { name })).closest("form");
  if (!form) throw new Error("Expected a form submit action");
  fireEvent.submit(form);
}

export async function reviewPrinters(view: View) {
  await click(view, "Manage");
  await click(view, "Check for new printers");
  await click(view, "Review printers");
}
