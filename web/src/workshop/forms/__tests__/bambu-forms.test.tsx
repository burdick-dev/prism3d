import { describe, expect, test } from "bun:test";
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { description } from "../../../__tests__/a11y";
import { fakeApi } from "../../../__tests__/fake-api";
import { coreOneModel, genericModel, printer, u1Model, x1cModel } from "../../__tests__/fixtures";
import { notices } from "../../data/requests";
import { WorkshopScreen } from "../../screen";
import { AddPrinter } from "../add-printer";
import { EditPrinter } from "../edit-printer";

const noop = () => {};
const x1c = printer({ name: "X1C", address: "192.168.19.70", model: x1cModel, serial: "00M09A350100123" });

async function chooseBambu() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole("combobox", { name: "Printer type" }));
  await user.click(screen.getByRole("option", { name: /Bambu Lab/ }));
  return user;
}

describe("adding a Bambu Lab printer", () => {
  test("is offered after Klipper / Moonraker and Prusa once the service lists Bambu models", async () => {
    const user = userEvent.setup();
    render(<AddPrinter models={[u1Model, coreOneModel, x1cModel]} notice={null} onCancel={noop} onSubmit={noop} />);
    await user.click(screen.getByRole("combobox", { name: "Printer type" }));
    expect(screen.getAllByRole("option").map((option) => option.querySelector("strong")?.textContent)).toEqual([
      "Klipper / Moonraker",
      "Prusa",
      "Bambu Lab",
    ]);
  });

  test("asks for the serial number and the LAN access code, and explains where each comes from", async () => {
    render(<AddPrinter models={[u1Model, x1cModel]} notice={null} onCancel={noop} onSubmit={noop} />);
    expect(screen.queryByLabelText("Serial number")).toBeNull();
    await chooseBambu();
    const serial = screen.getByLabelText("Serial number") as HTMLInputElement;
    expect(serial.required).toBe(true);
    expect(description(serial)).toBe("On the printer's screen under Settings › Device.");
    const code = screen.getByLabelText("LAN access code") as HTMLInputElement;
    expect(code.required).toBe(true);
    expect(code.type).toBe("password");
    expect(description(code)).toBe("The printer must be in LAN Only mode with Developer Mode on.");
    expect(screen.getByLabelText("Printer name").getAttribute("placeholder")).toBe("e.g. X1C");
  });

  test("sends the serial and access code, then returns to the list", async () => {
    const api = fakeApi({
      "GET /api/printers": { body: [] },
      "GET /api/printer-models": { body: [u1Model, genericModel, x1cModel] },
      "POST /api/printers": { status: 201, body: { id: "9" } },
    });
    render(<WorkshopScreen />);
    await userEvent.setup().click(await screen.findByRole("button", { name: "Add printer" }));
    const user = await chooseBambu();
    await user.type(screen.getByLabelText("Printer name"), "X1C");
    await user.type(screen.getByLabelText("Address"), "192.168.19.70");
    await user.type(screen.getByLabelText("Serial number"), "00M09A350100123");
    await user.type(screen.getByLabelText("LAN access code"), "12345678");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers")[0].body).toEqual({
      model: "bambu-x1c",
      name: "X1C",
      location: "",
      address: "192.168.19.70",
      serial: "00M09A350100123",
      token: "12345678",
    });
  });

  test("keeps the form open and says how to turn on Developer Mode when the printer refuses", async () => {
    fakeApi({
      "GET /api/printers": { body: [] },
      "GET /api/printer-models": { body: [u1Model, x1cModel] },
      "POST /api/printers": { status: 422, body: { error: "developer_mode" } },
    });
    render(<WorkshopScreen />);
    await userEvent.setup().click(await screen.findByRole("button", { name: "Add printer" }));
    const user = await chooseBambu();
    await user.type(screen.getByLabelText("Printer name"), "X1C");
    await user.type(screen.getByLabelText("Address"), "192.168.19.70");
    await user.type(screen.getByLabelText("Serial number"), "00M09A350100123");
    await user.type(screen.getByLabelText("LAN access code"), "12345678");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.developerMode);
    expect((screen.getByLabelText("Serial number") as HTMLInputElement).value).toBe("00M09A350100123");
  });
});

describe("editing a Bambu Lab printer", () => {
  function edit(overrides = {}) {
    render(
      <EditPrinter
        printer={{ ...x1c, ...overrides }}
        models={[x1cModel]}
        notice={null}
        onCancel={noop}
        onSubmit={noop}
      />,
    );
  }

  test("starts from the saved serial and keeps the saved access code unless a new one is entered", () => {
    edit({ has_token: true });
    expect((screen.getByLabelText("Serial number") as HTMLInputElement).value).toBe("00M09A350100123");
    const code = screen.getByLabelText("LAN access code");
    expect(code.getAttribute("placeholder")).toBe("An access code is saved");
    expect(description(code)).toBe("Leave empty to keep the saved code, or enter a new one.");
    expect(screen.queryByRole("button", { name: "Forget the saved key" })).toBeNull();
    expect(screen.getByText(/A new address, serial, or access code is tested/)).toBeTruthy();
  });

  test("posts a changed serial with the rest of the form", async () => {
    const user = userEvent.setup();
    edit({ has_token: true });
    const serial = screen.getByLabelText("Serial number");
    await user.clear(serial);
    await user.type(serial, "01P00A000000000");
    const form = screen.getByRole("button", { name: "Save changes" }).closest("form") as HTMLFormElement;
    expect(Object.fromEntries(new FormData(form))).toMatchObject({
      name: "X1C",
      address: "192.168.19.70",
      serial: "01P00A000000000",
      token: "",
      model: "bambu-x1c",
    });
  });
});
