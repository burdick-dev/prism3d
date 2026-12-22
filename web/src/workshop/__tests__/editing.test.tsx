import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { render, screen, within } from "../../__tests__/as-admin";
import { fakeApi } from "../../__tests__/fake-api";
import { nth } from "../../__tests__/items";
import { notices } from "../data/requests";
import { WorkshopScreen } from "../screen";
import { coreOneModel, genericModel as generic, printer, u1Model } from "./fixtures";
import { workshop } from "./workshop-api";

describe("editing and removing a printer", () => {
  async function openMenu(user: ReturnType<typeof userEvent.setup>) {
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Actions for U1" }));
  }

  test("an edit that forgets the saved key sends it as a boolean", async () => {
    const api = workshop();
    api.route("POST /api/printers/1", { status: 204 });
    const user = userEvent.setup();
    await openMenu(user);
    await user.click(screen.getByRole("button", { name: "Edit printer" }));
    expect((screen.getByLabelText("Printer name") as HTMLInputElement).value).toBe("U1");
    await user.click(screen.getByRole("button", { name: "Forget the saved key" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ forget_token: true, name: "U1" });
  });

  test.each([
    ["changes", "Lab"],
    ["clears", ""],
  ])("saving %s the saved location", async (_action, nextLocation) => {
    const savedPrinter = { ...printer(), location: "Workshop" };
    const api = workshop([savedPrinter]);
    api.route("POST /api/printers/1", { status: 204 });
    const user = userEvent.setup();
    await openMenu(user);
    await user.click(screen.getByRole("button", { name: "Edit printer" }));
    const location = screen.getByRole<HTMLInputElement>("textbox", { name: /Location/ });
    expect(location.value).toBe("Workshop");
    await user.clear(location);
    if (nextLocation) await user.type(location, nextLocation);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ location: nextLocation });
  });

  test("saving a printer that was removed returns to the list and says so", async () => {
    const api = workshop();
    api.route("POST /api/printers/1", { status: 404 });
    const user = userEvent.setup();
    await openMenu(user);
    await user.click(screen.getByRole("button", { name: "Edit printer" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.gone);
  });

  test("removing asks first, and a removal that fails leaves the printer", async () => {
    const api = workshop();
    api.route("DELETE /api/printers/1", { status: 500 });
    const user = userEvent.setup();
    await openMenu(user);
    await user.click(screen.getByRole("button", { name: "Remove printer" }));
    const dialog = screen.getByRole("alertdialog", { name: "Remove U1?" });
    await user.click(within(dialog).getByRole("button", { name: "Remove printer" }));
    expect((await within(dialog).findByRole("alert")).textContent).toBe(notices.failed);
  });

  test("a confirmed removal closes the dialog and the printer leaves the list", async () => {
    let removed = false;
    const api = fakeApi({
      "GET /api/printers": () => ({ body: removed ? [] : [printer({ name: "U1" })] }),
      "GET /api/printer-models": { body: [u1Model] },
      "DELETE /api/printers/1": () => {
        removed = true;
        return { status: 204 };
      },
    });
    const user = userEvent.setup();
    await openMenu(user);
    await user.click(screen.getByRole("button", { name: "Remove printer" }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Remove printer" }));
    expect(await screen.findByRole("heading", { name: "No printers yet" })).toBeTruthy();
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.sent("DELETE", "/api/printers/1")).toHaveLength(1);
  });
});

describe("editing a Prusa", () => {
  test("changing address asks for a new key and lets an open printer be saved without one", async () => {
    const api = workshop([printer({ name: "Core", model: coreOneModel, has_token: true })]);
    api.route("POST /api/printers/1", { status: 422, body: { error: "new_prusalink_key" } });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Actions for Core" }));
    await user.click(screen.getByRole("button", { name: "Edit printer" }));
    const address = screen.getByLabelText("Address");
    await user.clear(address);
    await user.type(address, "other.local");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect((await screen.findByRole("alert")).textContent).toBe(
      "Enter the PrusaLink API key for the new address or forget the saved key.",
    );
    await user.click(screen.getByRole("button", { name: "Forget the saved key" }));
    api.route("POST /api/printers/1", { status: 204 });
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 1).body).toMatchObject({
      address: "other.local",
      forget_token: true,
      token: "",
    });
  });

  test("editing a Prusa offers only Prusa models", async () => {
    fakeApi({
      "GET /api/printers": { body: [printer({ name: "Core", model: coreOneModel })] },
      "GET /api/printer-models": { body: [u1Model, coreOneModel, generic] },
    });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Actions for Core" }));
    await user.click(screen.getByRole("button", { name: "Edit printer" }));
    await user.click(screen.getByRole("combobox", { name: "Model" }));
    const models = within(screen.getByRole("listbox", { name: "Model" }));
    expect(models.getAllByRole("option")).toHaveLength(1);
    expect(models.getByRole("option", { name: /Prusa CORE One/ })).toBeTruthy();
  });
});
