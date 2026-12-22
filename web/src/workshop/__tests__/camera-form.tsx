import userEvent from "@testing-library/user-event";
import { render, screen } from "../../__tests__/as-admin";
import { nth } from "../../__tests__/items";
import type { Printer, PrinterModel } from "../data/printers";
import { WorkshopScreen } from "../screen";
import { printer } from "./fixtures";
import { openAdd, workshop } from "./workshop-api";

export const button = (name: string) => screen.getByRole("button", { name });
export const source = (name: string) => screen.getByRole<HTMLInputElement>("radio", { name });
export const still = () => screen.getByRole<HTMLInputElement>("textbox", { name: "Snapshot URL (optional)" });
export const editPath = "/api/printers/1";
export const devicesPath = "/api/printers/usb-cameras";

export async function edit(overrides: Partial<Printer>, devices?: { id: string; name: string }[]) {
  const api = workshop([printer(overrides)]);
  if (devices) api.route(`GET ${devicesPath}`, { body: { devices } });
  api.route(`POST ${editPath}`, { status: 204 });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Actions for U1" }));
  await user.click(button("Edit printer"));
  async function save() {
    await user.click(button("Save changes"));
    await screen.findByRole("heading", { name: "Printers" });
    return nth(api.sent("POST", editPath), 0).body;
  }
  return { api, user, save };
}

export async function add(model: PrinterModel) {
  const api = workshop([]);
  api.route("GET /api/printer-models", { body: [model] });
  api.route("POST /api/printers", { status: 201, body: { id: "9" } });
  const user = await openAdd();
  await user.type(await screen.findByLabelText("Printer name"), "Bench");
  await user.type(screen.getByLabelText("Address"), "bench.local");
  return { api, user };
}
