import { describe, expect, test } from "bun:test";
import userEvent from "@testing-library/user-event";
import { description } from "../../../__tests__/a11y";
import { act, render, screen } from "../../../__tests__/as-admin";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { coreOneModel, genericModel, printer, u1Model, x1cModel } from "../../__tests__/fixtures";
import type { PrinterDraft } from "../../data/bambu-setup";
import type { Printer } from "../../data/printers";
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
const editPath = "/api/printers/1";
const editCheck = `POST ${editPath}/bambu-check`;
const revision = "624244d8-6067-4968-bc3b-73afe604dd01";
const replacementRevision = "624244d8-6067-4968-bc3b-73afe604dd02";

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
    "GET /api/printers": {
      body: [{ ...x1c, has_token: true, developer_mode, bambu_controls, connection_revision: revision }],
    },
    "GET /api/printer-models": { body: [x1cModel] },
    [`POST ${editPath}`]: { status: 204 },
  });
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Actions for X1C" }));
  await user.click(screen.getByRole("button", { name: "Edit printer" }));
  return { api, user };
}

async function confirmManual(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: "I checked Developer Mode" }));
  await user.keyboard(" ");
  await user.click(screen.getByRole("button", { name: "Allow controls" }));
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
      "Prusa Connect",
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
    expect(nth(api.sent("POST", "/api/printers/bambu-check"), 0).body).toEqual(newPrinter);
    expect(api.sent("POST", "/api/printers")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Save printer" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers"), 0).body).toEqual({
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
    expect(nth(api.sent("POST", "/api/printers"), 0).body).toMatchObject({ bambu_controls: "monitoring_only" });
  });
});

describe("recovering from Bambu connection check failures", () => {
  test("a rejected certificate keeps the Add draft out of the monitoring and save steps", async () => {
    const api = setupAdd();
    api.route(addCheck, { status: 422, body: { error: "bambu_certificate" } });
    const user = await fillAdd();
    await user.click(screen.getByRole("button", { name: "Check connection" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/could not verify the Bambu printer's certificate/);
    expect(screen.getByLabelText<HTMLInputElement>("Address").value).toBe(newPrinter.address);
    expect(screen.queryByRole("button", { name: /monitoring only|I checked Developer Mode|Save printer/ })).toBeNull();
  });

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
    expect(nth(api.sent("POST", "/api/printers"), 0).body).toMatchObject({ ...newPrinter, bambu_controls: "manual" });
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
    expect(description(code)).toBe(
      "Leave empty to keep the saved code at this address. If the address changes, enter the code again.",
    );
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
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ name: "Printing lab", token: "" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).not.toHaveProperty("bambu_controls");
  });

  test("stages Return to monitoring only without probing or writing before Save changes", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    await user.click(screen.getByRole("button", { name: "Return to monitoring only" }));
    expect(screen.getByText("Monitoring only · Developer Mode not verified")).toBeTruthy();
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers/1/bambu-check")).toHaveLength(0);
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ bambu_controls: "monitoring_only" });
  });

  test("a recheck reporting Off does not offer manual controls or resubmit manual permission", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    api.route(editCheck, { body: { developer_mode: "off" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: "Developer Mode is off" });
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    expect(nth(api.sent("POST", "/api/printers/1/bambu-check"), 0).body).toMatchObject({
      address: x1c.address,
      serial: x1c.serial,
      token: "",
    });
    expect(api.sent("POST", "/api/printers/1")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Continue monitoring only" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({ bambu_controls: "monitoring_only" });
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
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({
      address: "printer2.local",
      bambu_controls: "monitoring_only",
    });
  });
});

describe("saving after a Bambu control check", () => {
  test.each(["saved", "staged"])(
    "a reliable On supersedes %s manual confirmation in the edit draft",
    async (source) => {
      const { api, user } = await openEdit("unverified", source === "saved" ? "manual" : "monitoring_only");
      if (source === "staged") await confirmManual(user);
      api.route(editCheck, { body: { developer_mode: "on" } });
      await user.click(screen.getByRole("button", { name: "Recheck controls" }));
      await screen.findByRole("heading", { name: "Developer Mode is on" });
      await user.click(screen.getByRole("button", { name: "Cancel" }));
      expect(screen.getByText("Developer Mode is on")).toBeTruthy();
      expect(screen.queryByRole("button", { name: "Return to monitoring only" })).toBeNull();
      expect(api.sent("POST", editPath)).toHaveLength(0);
      await user.click(screen.getByRole("button", { name: "Save changes" }));
      await screen.findByRole("button", { name: "Add printer" });
      expect(nth(api.sent("POST", editPath), 0).body).not.toHaveProperty("bambu_controls");
    },
  );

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
    expect(nth(api.sent("POST", "/api/printers/1"), 0).body).toMatchObject({
      token: "",
      bambu_controls: "manual",
    });
  });
});

describe("rechecking the Bambu edit draft", () => {
  test("retries against the changed connection and binds its confirmation to the saved revision", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    const address = screen.getByLabelText("Address");
    await user.clear(address);
    await user.type(address, "replacement.local");
    const draft = { address: "replacement.local", serial: x1c.serial, token: "", connection_revision: revision };

    api.route(editCheck, { body: { developer_mode: "off" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    api.route(editCheck, { body: { developer_mode: "unverified" } });
    await user.click(await screen.findByRole("button", { name: "Check again" }));
    await confirmManual(user);

    expect(api.sent("POST", `${editPath}/bambu-check`).map(({ body }) => body)).toEqual([
      expect.objectContaining(draft),
      expect.objectContaining(draft),
    ]);
    expect(api.sent("POST", editPath)).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("button", { name: "Add printer" });
    expect(nth(api.sent("POST", editPath), 0).body).toMatchObject({ ...draft, bambu_controls: "manual" });
  });

  test("an Unverified recheck replaces staged verified controls even when dismissed", async () => {
    const { api, user } = await openEdit("unverified");
    api.route(editCheck, { body: { developer_mode: "on" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await user.click(await screen.findByRole("button", { name: "Use verified controls" }));

    api.route(editCheck, { body: { developer_mode: "unverified" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: "Monitoring works" });
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("button", { name: "Add printer" });

    expect(nth(api.sent("POST", editPath), 0).body).toMatchObject({ bambu_controls: "monitoring_only" });
  });

  test("cancelling a pending recheck leaves the staged choice intact", async () => {
    const { api, user } = await openEdit("unverified");
    await confirmManual(user);
    const pending = Promise.withResolvers<{ body: { developer_mode: "off" } }>();
    api.route(editCheck, () => pending.promise);
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: "Checking the printer…" });
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await act(async () => pending.resolve({ body: { developer_mode: "off" } }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("button", { name: "Add printer" });

    expect(nth(api.sent("POST", editPath), 0).body).toMatchObject({ bambu_controls: "manual" });
  });
});

describe("recovering from a refused Bambu edit check or save", () => {
  test("a rejected certificate gives specific advice without opening a controls confirmation", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    api.route(editCheck, { status: 422, body: { error: "bambu_certificate" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    expect((await screen.findByRole("alert")).textContent).toMatch(/check the printer's address and serial number/i);
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
  });

  test("a staged withdrawal can still be saved after the printer fails a recheck", async () => {
    const { api, user } = await openEdit("unverified", "manual");
    await user.click(screen.getByRole("button", { name: "Return to monitoring only" }));
    api.route(editCheck, { status: 422, body: { error: "unreachable" } });
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.unreachable);
    expect(screen.getByText("Save changes to apply this choice.")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    await screen.findByRole("button", { name: "Add printer" });

    expect(nth(api.sent("POST", editPath), 0).body).toMatchObject({
      address: x1c.address,
      token: "",
      connection_revision: revision,
      bambu_controls: "monitoring_only",
    });
  });

  test("a stale save clears staged enabling without restoring the saved confirmation", async () => {
    const { api, user } = await openEdit("unverified");
    await confirmManual(user);
    api.route(`POST ${editPath}`, { status: 409, body: { error: "printer_changed" } });
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    expect((await screen.findByRole("alert")).textContent).toBe(notices.printerChanged);
    expect(screen.getByText("Controls not checked for this connection")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    expect(screen.queryByText("Save changes to apply this choice.")).toBeNull();
    expect(nth(api.sent("POST", editPath), 0).body).toMatchObject({
      connection_revision: revision,
      bambu_controls: "manual",
    });
    const address = screen.getByLabelText("Address");
    await user.clear(address);
    await user.type(address, x1c.address);
    expect(screen.getByText("Controls not checked for this connection")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
  });
});

function openBoundEdit() {
  const submitted: PrinterDraft[] = [];
  const form = (overrides: Partial<Printer>) => (
    <EditPrinter
      printer={{ ...x1c, has_token: true, developer_mode: "unverified", connection_revision: revision, ...overrides }}
      models={[x1cModel]}
      notice={null}
      onCancel={noop}
      onSubmit={(draft) => submitted.push(draft)}
    />
  );
  const { rerender } = render(form({}));
  return { submitted, refresh: (overrides: Partial<Printer>) => rerender(form(overrides)), user: userEvent.setup() };
}

describe("binding an open Bambu edit to its saved connection", () => {
  test("an open edit keeps the revision it checked even when the fleet reports another binding", async () => {
    const api = fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
    const { submitted, refresh, user } = openBoundEdit();
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await confirmManual(user);
    refresh({ connection_revision: replacementRevision, developer_mode: "off", bambu_controls: "monitoring_only" });
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    expect(nth(api.sent("POST", `${editPath}/bambu-check`), 0).body).toMatchObject({ connection_revision: revision });
    expect(submitted[0]).toMatchObject({ connection_revision: revision, token: "", bambu_controls: "manual" });
  });

  test("a fleet replacement does not make the changed address the open form's saved connection", async () => {
    const { submitted, refresh, user } = openBoundEdit();
    await user.clear(screen.getByLabelText("Address"));
    await user.type(screen.getByLabelText("Address"), "replacement.local");
    refresh({ address: "replacement.local", connection_revision: replacementRevision });
    await user.click(screen.getByRole("button", { name: "Save changes" }));

    expect(submitted[0]).toMatchObject({
      address: "replacement.local",
      connection_revision: revision,
      bambu_controls: "monitoring_only",
    });
  });
});

describe("an open Bambu edit receiving fleet Developer Mode reports", () => {
  test.each([
    ["off", "Developer Mode is off"],
    ["unverified", "Monitoring works"],
  ] as const)("later fleet On supersedes a cached %s recheck for the saved connection", async (mode, result) => {
    fakeApi({ [editCheck]: { body: { developer_mode: mode } } });
    const { refresh, user } = openBoundEdit();
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: result });

    refresh({ developer_mode: "on", bambu_controls: "verified" });
    expect(screen.queryByRole("heading", { name: "Developer Mode is on" })).not.toBeNull();
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("Developer Mode is on")).toBeTruthy();
  });

  test("later fleet On retires staged manual consent even if the fleet later reports Unverified", async () => {
    fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
    const { submitted, refresh, user } = openBoundEdit();
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await confirmManual(user);

    refresh({ developer_mode: "on", bambu_controls: "verified" });
    expect(screen.queryByText("Developer Mode is on")).not.toBeNull();
    refresh({ developer_mode: "unverified", bambu_controls: "monitoring_only" });
    expect(screen.getByRole("button", { name: "I checked Developer Mode" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(submitted[0]).not.toHaveProperty("bambu_controls");
  });

  test("later fleet Off supersedes a cached recheck result for the same connection", async () => {
    fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
    const { submitted, refresh, user } = openBoundEdit();
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await screen.findByRole("heading", { name: "Monitoring works" });
    refresh({ developer_mode: "off", bambu_controls: "monitoring_only" });

    expect(screen.queryByRole("heading", { name: "Developer Mode is off" })?.textContent).toBe("Developer Mode is off");
    expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByText("Monitoring only · Developer Mode is off")).toBeTruthy();
    expect(submitted).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(submitted[0]).toMatchObject({ token: "", connection_revision: revision });
    expect(submitted[0]).not.toHaveProperty("bambu_controls");
  });

  test.each(["fields", "recheck"])(
    "fleet Off retires manual staged from %s even after a later Unverified report",
    async (source) => {
      fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
      const { submitted, refresh, user } = openBoundEdit();
      if (source === "recheck") await user.click(screen.getByRole("button", { name: "Recheck controls" }));
      await confirmManual(user);

      refresh({ developer_mode: "off", bambu_controls: "monitoring_only" });
      expect(Boolean(screen.queryByText("Monitoring only · Developer Mode is off"))).toBe(true);
      refresh({ developer_mode: "unverified", bambu_controls: "monitoring_only" });
      expect(Boolean(screen.queryByRole("button", { name: "I checked Developer Mode" }))).toBe(true);
      expect(submitted).toEqual([]);
      await user.click(screen.getByRole("button", { name: "Save changes" }));
      expect(submitted[0]).toMatchObject({
        token: "",
        connection_revision: revision,
        bambu_controls: "monitoring_only",
      });
    },
  );

  test("fleet Off closes an open confirmation and discards its checked box", async () => {
    fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
    const { submitted, refresh, user } = openBoundEdit();
    await user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await user.click(await screen.findByRole("button", { name: "I checked Developer Mode" }));
    await user.keyboard(" ");
    expect((screen.getByRole("button", { name: "Allow controls" }) as HTMLButtonElement).disabled).toBe(false);

    refresh({ developer_mode: "off", bambu_controls: "monitoring_only" });
    expect(Boolean(screen.queryByRole("button", { name: "Allow controls" }))).toBe(false);
    expect(Boolean(screen.queryByRole("button", { name: "I checked Developer Mode" }))).toBe(false);
    refresh({ developer_mode: "unverified", bambu_controls: "monitoring_only" });
    expect(screen.queryByRole("heading", { name: "Allow controls?" })).toBeNull();

    await confirmManual(user);
    expect(submitted).toEqual([]);
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(submitted[0]).toMatchObject({ token: "", connection_revision: revision, bambu_controls: "manual" });
  });
});

const conclusiveFleetReports = [
  { developer_mode: "off", bambu_controls: "monitoring_only" },
  { developer_mode: "on", bambu_controls: "verified" },
] as const;

describe("reconciling fleet reports with a Bambu edit check", () => {
  test("a successful retry honors newer fleet On without discarding a staged withdrawal", async () => {
    const api = fakeApi({ [editCheck]: { body: { developer_mode: "off" } } });
    const { refresh, submitted, user } = openBoundEdit();
    const recheck = () => user.click(screen.getByRole("button", { name: "Recheck controls" }));
    await recheck();
    await user.click(await screen.findByRole("button", { name: "Continue monitoring only" }));

    api.route(editCheck, { status: 422, body: { error: "unreachable" } });
    await recheck();
    await screen.findByRole("alert");

    const pending = Promise.withResolvers<{ body: { developer_mode: "on" } }>();
    api.route(editCheck, () => pending.promise);
    await recheck();
    refresh({ developer_mode: "on", bambu_controls: "verified" });
    expect(screen.getByRole("heading", { name: "Checking the printer…" })).toBeTruthy();
    await act(async () => pending.resolve({ body: { developer_mode: "on" } }));
    expect(screen.queryByRole("heading", { name: "Developer Mode is on" })).not.toBeNull();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    await user.click(screen.getByRole("button", { name: "Save changes" }));
    expect(submitted[0]).toMatchObject({ bambu_controls: "monitoring_only" });
  });

  test.each(conclusiveFleetReports)(
    "an in-flight same-connection check cannot replace newer fleet $developer_mode",
    async (fleet) => {
      const pending = Promise.withResolvers<{ body: { developer_mode: "unverified" } }>();
      fakeApi({ [editCheck]: () => pending.promise });
      const { refresh, user } = openBoundEdit();
      await user.click(screen.getByRole("button", { name: "Recheck controls" }));
      await screen.findByRole("heading", { name: "Checking the printer…" });
      refresh(fleet);
      await act(async () => pending.resolve({ body: { developer_mode: "unverified" } }));

      expect(screen.queryByRole("heading", { name: `Developer Mode is ${fleet.developer_mode}` })).not.toBeNull();
      expect(screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
    },
  );

  test.each(conclusiveFleetReports)(
    "an unchanged fleet $developer_mode snapshot does not mask a fresh recheck",
    async (fleet) => {
      fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
      const { refresh, user } = openBoundEdit();
      refresh(fleet);
      await user.click(screen.getByRole("button", { name: "Recheck controls" }));
      await screen.findByRole("heading", { name: "Monitoring works" });
      refresh({ ...fleet, name: "Renamed X1C" });

      expect(screen.getByRole("button", { name: "I checked Developer Mode" })).toBeTruthy();
    },
  );

  test.each(conclusiveFleetReports)(
    "fleet $developer_mode does not invalidate a confirmation for a different draft access code",
    async (fleet) => {
      const api = fakeApi({ [editCheck]: { body: { developer_mode: "unverified" } } });
      const { submitted, refresh, user } = openBoundEdit();
      await user.type(screen.getByLabelText("LAN access code"), newPrinter.token);
      await user.click(screen.getByRole("button", { name: "Recheck controls" }));
      await user.click(await screen.findByRole("button", { name: "I checked Developer Mode" }));
      refresh(fleet);
      await user.keyboard(" ");
      await user.click(screen.getByRole("button", { name: "Allow controls" }));
      await user.click(screen.getByRole("button", { name: "Save changes" }));

      expect(nth(api.sent("POST", `${editPath}/bambu-check`), 0).body).toMatchObject({
        token: newPrinter.token,
        connection_revision: revision,
      });
      expect(submitted[0]).toMatchObject({
        token: newPrinter.token,
        connection_revision: revision,
        bambu_controls: "manual",
      });
    },
  );
});
