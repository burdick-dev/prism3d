import { describe, expect, test } from "bun:test";
import { act, render, screen } from "@testing-library/react";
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
const newPrinter = {
  model: "bambu-x1c",
  name: "X1C",
  location: "",
  address: "192.168.19.70",
  serial: "00M09A350100123",
  token: "12345678",
};
const addCheck = "POST /api/printers/bambu-check";
const editCheck = "POST /api/printers/1/bambu-check";

async function chooseBambu() {
  const user = userEvent.setup();
  await user.click(await screen.findByRole("combobox", { name: "Printer type" }));
  await user.click(screen.getByRole("option", { name: /Bambu Lab/ }));
  return user;
}

async function fillAdd() {
  render(<WorkshopScreen />);
  await userEvent.setup().click(await screen.findByRole("button", { name: "Add printer" }));
  const user = await chooseBambu();
  await user.type(screen.getByLabelText("Printer name"), newPrinter.name);
  await user.type(screen.getByLabelText("Address"), newPrinter.address);
  await user.type(screen.getByLabelText("Serial number"), newPrinter.serial);
  await user.type(screen.getByLabelText("LAN access code"), newPrinter.token);
  return user;
}

function setupAdd() {
  return fakeApi({
    "GET /api/printers": { body: [] },
    "GET /api/printer-models": { body: [u1Model, genericModel, x1cModel] },
    "POST /api/printers": { status: 201, body: { id: "9" } },
  });
}

async function openEdit(developer_mode: "unverified" | "off", bambu_controls = "monitoring_only") {
  const api = fakeApi({
    "GET /api/printers": { body: [{ ...x1c, has_token: true, developer_mode, bambu_controls }] },
    "GET /api/printer-models": { body: [x1cModel] },
    "POST /api/printers/1": { status: 204 },
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Actions for X1C" }));
  await user.click(screen.getByRole("button", { name: "Edit printer" }));
  return { api, user };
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
    expect(description(code)).toMatch(/Developer Mode is needed for controls/);
    expect(screen.getByLabelText("Printer name").getAttribute("placeholder")).toBe("e.g. X1C");
  });

  test("checks the draft before saving when Developer Mode is on", async () => {
    const api = setupAdd();
    api.route(addCheck, { body: { developer_mode: "on" } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    const heading = await screen.findByRole("heading", { name: "Developer Mode is on" });
    expect(document.activeElement).toBe(heading);
    expect(api.sent("POST", "/api/printers/bambu-check")[0].body).toEqual(newPrinter);
    expect(api.sent("POST", "/api/printers")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Save printer" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers")[0].body).toEqual({
      ...newPrinter,
      bambu_controls: "verified",
    });
  });

  test.each([
    ["off", "Developer Mode is off", "Continue monitoring only"],
    ["unverified", "Monitoring works", "Save for monitoring only"],
  ])("keeps monitoring available when Developer Mode is %s", async (developer_mode, result, primary) => {
    const api = setupAdd();
    api.route(addCheck, { body: { developer_mode } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    await screen.findByRole("heading", { name: result });
    const manual = screen.queryByRole("button", { name: "I checked Developer Mode" });
    expect(Boolean(manual)).toBe(developer_mode === "unverified");
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Cancel" }));
    await user.tab();
    expect(document.activeElement).toBe(manual ?? screen.getByRole("button", { name: "Check again" }));
    await user.tab();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: primary }));
    await user.keyboard("{Enter}");
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers")[0].body).toMatchObject({ bambu_controls: "monitoring_only" });
  });
});

describe("recovering from Bambu connection check failures", () => {
  test("checks again with the same draft and keeps it editable if a retry fails", async () => {
    const api = setupAdd();
    api.route(addCheck, { body: { developer_mode: "off" } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    await screen.findByRole("heading", { name: "Developer Mode is off" });
    api.route(addCheck, { status: 422, body: { error: "token_refused" } });
    await user.click(screen.getByRole("button", { name: "Check again" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.keyRefused);
    expect(api.sent("POST", "/api/printers/bambu-check").map(({ body }) => body)).toEqual([newPrinter, newPrinter]);
    expect(api.sent("POST", "/api/printers")).toHaveLength(0);
    expect(screen.getByLabelText<HTMLInputElement>("LAN access code").value).toBe(newPrinter.token);
    expect(screen.queryByRole("button", { name: /monitoring only|I checked Developer Mode/ })).toBeNull();
  });

  test("a lost check keeps the draft and offers no way to save before checking again", async () => {
    const api = setupAdd();
    api.route(addCheck, () => Promise.reject(new TypeError("Failed to fetch")));
    const user = await fillAdd();
    const check = screen.getByRole("button", { name: "Check connection" });
    await user.click(check);
    expect((await screen.findByRole("alert")).textContent).toBe(
      "The connection was lost before the printer check finished. Try the check again.",
    );
    expect(screen.getByLabelText<HTMLInputElement>("Address").value).toBe(newPrinter.address);
    expect(screen.getByLabelText<HTMLInputElement>("LAN access code").value).toBe(newPrinter.token);
    expect(screen.queryByRole("button", { name: /monitoring only|I checked Developer Mode|Save printer/ })).toBeNull();
    expect(api.sent("POST", "/api/printers")).toHaveLength(0);

    api.route(addCheck, { body: { developer_mode: "unverified" } });
    await user.click(check);
    await screen.findByRole("button", { name: "Save for monitoring only" });
  });
});

describe("confirming and saving a Bambu Lab printer", () => {
  test("only allows manual controls after a fresh explicit confirmation", async () => {
    const api = setupAdd();
    api.route(addCheck, { body: { developer_mode: "unverified" } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    await user.click(await screen.findByRole("button", { name: "I checked Developer Mode" }));
    const checkbox = screen.getByRole<HTMLInputElement>("checkbox", { name: /both on/ });
    expect(document.activeElement).toBe(checkbox);
    const save = screen.getByRole<HTMLButtonElement>("button", { name: "Save and allow controls" });
    expect(save.disabled).toBe(true);
    await user.keyboard(" ");
    expect(save.disabled).toBe(false);
    await user.click(screen.getByRole("button", { name: "Back" }));
    expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Monitoring works" }));
    await user.click(screen.getByRole("button", { name: "I checked Developer Mode" }));
    expect(screen.getByRole<HTMLInputElement>("checkbox", { name: /both on/ }).checked).toBe(false);
    expect(api.sent("POST", "/api/printers")).toHaveLength(0);
    await user.keyboard(" ");
    await user.click(screen.getByRole("button", { name: "Save and allow controls" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers")[0].body).toMatchObject({ ...newPrinter, bambu_controls: "manual" });
  });

  test("focuses the checking heading until a useful status arrives", async () => {
    const api = setupAdd();
    const pending = Promise.withResolvers<{ body: { developer_mode: "on" } }>();
    api.route(addCheck, () => pending.promise);
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    const checking = screen.getByRole("heading", { name: "Checking the printer…" });
    expect(document.activeElement).toBe(checking);
    expect(screen.queryByRole("button", { name: "Save printer" })).toBeNull();
    await act(async () => pending.resolve({ body: { developer_mode: "on" } }));
    expect(document.activeElement).toBe(screen.getByRole("heading", { name: "Developer Mode is on" }));
  });

  test("an unknown successful check response cannot be saved as monitoring or manual", async () => {
    const api = setupAdd();
    api.route(addCheck, { body: { developer_mode: "unknown" } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/did not return a usable result/);
    expect(screen.queryByRole("button", { name: /monitoring only|I checked Developer Mode/ })).toBeNull();
    expect(api.sent("POST", "/api/printers")).toHaveLength(0);
  });

  test("a stale save refusal requires checking again and retains the connection fields", async () => {
    const api = setupAdd();
    api.route(addCheck, { body: { developer_mode: "on" } });
    api.route("POST /api/printers", { status: 422, body: { error: "developer_mode" } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    await user.click(await screen.findByRole("button", { name: "Save printer" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/check the connection again/i);
    expect(screen.getByLabelText<HTMLInputElement>("LAN access code").value).toBe(newPrinter.token);
    expect(screen.queryByRole("button", { name: "Save printer" })).toBeNull();
    api.route(addCheck, { body: { developer_mode: "off" } });
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    await screen.findByRole("heading", { name: "Developer Mode is off" });
    expect(api.sent("POST", "/api/printers")).toHaveLength(1);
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

describe("changing saved Bambu Lab controls", () => {
  test("a metadata-only edit does not check or resubmit the saved manual permission", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    expect(screen.getByText("Controls enabled manually · Not verified by Prism3D")).toBeTruthy();
    const name = screen.getByLabelText("Printer name");
    await user.clear(name);
    await user.type(name, "Printing lab");
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers/1/bambu-check")).toHaveLength(0);
    expect(api.sent("POST", "/api/printers/1")[0].body).toMatchObject({ name: "Printing lab", token: "" });
    expect(api.sent("POST", "/api/printers/1")[0].body).not.toHaveProperty("bambu_controls");
  });

  test("stages Return to monitoring only without probing or writing before Save changes", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    await user.click(screen.getByRole("button", { name: "Return to monitoring only" }));
    expect(screen.getByText("Monitoring only · Developer Mode not verified")).toBeTruthy();
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers/1/bambu-check")).toHaveLength(0);
    expect(api.sent("POST", "/api/printers/1")[0].body).toMatchObject({ bambu_controls: "monitoring_only" });
  });

  test("a recheck reporting Off does not offer manual controls or resubmit manual permission", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    api.route(editCheck, { body: { developer_mode: "off" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: "Developer Mode is off" });
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    expect(api.sent("POST", "/api/printers/1/bambu-check")[0].body).toMatchObject({
      address: x1c.address,
      serial: x1c.serial,
      token: "",
    });
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Continue monitoring only" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers/1")[0].body).toMatchObject({ bambu_controls: "monitoring_only" });
  });

  test("a changed address drops manual permission staged from a confirmation", async () => {
    const { api, user } = await openEdit("unverified");
    await user.click(screen.getByRole("button", { name: "I checked Developer Mode" }));
    await user.keyboard(" ");
    await user.click(screen.getByRole("button", { name: "Allow controls" }));
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
    const address = screen.getByLabelText("Address");
    await user.clear(address);
    await user.type(address, "printer2.local");
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers/1")[0].body).toMatchObject({
      address: "printer2.local",
      bambu_controls: "monitoring_only",
    });
  });
});

describe("saving after a Bambu control check", () => {
  test("an open edit keeps the revision it checked even when the fleet reports another binding", async () => {
    const original = "624244d8-6067-4968-bc3b-73afe604dd01";
    const replacement = "624244d8-6067-4968-bc3b-73afe604dd02";
    const api = fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
    const submitted: unknown[] = [];
    const user = userEvent.setup();
    const form = (revision: string) => (
      <EditPrinter
        printer={{ ...x1c, has_token: true, developer_mode: "unverified", connection_revision: revision }}
        models={[x1cModel]}
        notice={null}
        onCancel={noop}
        onSubmit={(draft) => submitted.push(draft)}
      />
    );
    const { rerender } = render(form(original));
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await user.click(await screen.findByRole("button", { name: "I checked Developer Mode" }));
    await user.keyboard(" ");
    await user.click(screen.getByRole("button", { name: "Allow controls" }));
    rerender(form(replacement));
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    expect(api.sent("POST", "/api/printers/1/bambu-check")[0].body).toMatchObject({ connection_revision: original });
    expect(submitted[0]).toMatchObject({ connection_revision: original, token: "", bambu_controls: "manual" });
  });

  test("a reliable On supersedes a saved manual label in the edit draft", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    api.route(editCheck, { body: { developer_mode: "on" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: "Developer Mode is on" });
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("Developer Mode is on")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Return to monitoring only" })).toBeNull();
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
  });

  test("a reliable Off remains in the draft after a rejected save", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    api.route(editCheck, { body: { developer_mode: "off" } });
    api.route("POST /api/printers/1", { status: 500 });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await user.click(await screen.findByRole("button", { name: "Continue monitoring only" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("alert");
    expect(screen.getByText("Monitoring only · Developer Mode is off")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /I checked Developer Mode|Return to monitoring only/ })).toBeNull();
  });

  test("an edit confirmation is only sent with Save changes", async () => {
    const { api, user } = await openEdit("unverified");
    await user.click(screen.getByRole("button", { name: "I checked Developer Mode" }));
    await user.keyboard(" ");
    await user.click(screen.getByRole("button", { name: "Allow controls" }));
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("button", { name: "Add printer" });
    expect(api.sent("POST", "/api/printers/1")[0].body).toMatchObject({
      token: "",
      bambu_controls: "manual",
    });
  });
});
