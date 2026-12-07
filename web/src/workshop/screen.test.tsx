import { describe, expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../test/fake-api";
import { coreOneModel, genericModel as generic, printer, u1Model } from "./fixtures";
import { notices } from "./requests";
import { WorkshopScreen } from "./screen";

function workshop(printers = [printer({ name: "U1", has_token: true })]) {
  return fakeApi({
    "GET /api/printers": { body: printers },
    "GET /api/printer-models": { body: [u1Model, generic] },
  });
}

async function openAdd() {
  const user = userEvent.setup();
  render(<WorkshopScreen />);
  await user.click(await screen.findByRole("button", { name: "Add printer" }));
  return user;
}

describe("the workshop list", () => {
  test("shows each printer from the API", async () => {
    workshop([printer({ id: "1", name: "U1" }), printer({ id: "2", name: "Bench" })]);
    render(<WorkshopScreen />);
    expect(await screen.findByRole("heading", { name: "U1" })).toBeTruthy();
    expect(screen.getByRole("heading", { name: "Bench" })).toBeTruthy();
  });

  test("filters by name and hides offline printers", async () => {
    workshop([printer({ id: "1", name: "U1" }), printer({ id: "2", name: "Bench", status: "unavailable" })]);
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await screen.findByRole("heading", { name: "Bench" });
    await user.click(screen.getByRole("checkbox", { name: "Hide offline" }));
    expect(screen.queryByRole("heading", { name: "Bench" })).toBeNull();
    await user.type(screen.getByRole("textbox", { name: "Find a printer" }), "zz");
    expect(await screen.findByText("No matching printers")).toBeTruthy();
  });

  test("says when the list cannot be read", async () => {
    fakeApi({ "GET /api/printers": { status: 500 }, "GET /api/printer-models": { body: [] } });
    render(<WorkshopScreen />);
    expect((await screen.findByRole("alert")).textContent).toBe(notices.unread);
  });

  test("sends a signed-out caller to sign in", async () => {
    const api = fakeApi({ "GET /api/printers": { status: 401 }, "GET /api/printer-models": { body: [] } });
    render(<WorkshopScreen />);
    await waitFor(() => expect(api.navigations()).toEqual(["/login?next=%2F"]));
  });
});

describe("adding a printer", () => {
  test("sends the chosen model and fields as JSON, then returns to the list", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", { status: 201, body: { id: "9" } });
    const user = await openAdd();
    await user.click(await screen.findByRole("combobox", { name: "Printer model" }));
    await user.click(screen.getByRole("option", { name: /Other Moonraker printer/ }));
    await user.type(screen.getByLabelText("Printer name"), "Bench");
    await user.type(screen.getByLabelText("Address"), "bench.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect(await screen.findByRole("heading", { name: "Printers" })).toBeTruthy();
    expect(api.sent("POST", "/api/printers")[0].body).toEqual({
      model: "other-moonraker",
      name: "Bench",
      address: "bench.local",
      token: "",
    });
  });

  test("keeps the form open and explains a refused API key", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", { status: 422, body: { error: "token_refused" } });
    const user = await openAdd();
    await user.type(screen.getByLabelText("Printer name"), "U1");
    await user.type(screen.getByLabelText("Address"), "u1.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.keyRefused);
    expect(screen.getByRole("heading", { name: "Add printer" })).toBeTruthy();
  });

  test("says the request never arrived when the network fails", async () => {
    const api = workshop([]);
    api.route("POST /api/printers", () => {
      throw new Error("offline");
    });
    const user = await openAdd();
    await user.type(screen.getByLabelText("Printer name"), "U1");
    await user.type(screen.getByLabelText("Address"), "u1.local");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.lost);
  });

  test("cancel returns to the list without sending anything", async () => {
    const api = workshop([]);
    const user = await openAdd();
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(await screen.findByRole("heading", { name: "Printers" })).toBeTruthy();
    expect(api.sent("POST", "/api/printers")).toEqual([]);
  });
});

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
    expect(api.sent("POST", "/api/printers/1")[0].body).toMatchObject({ forget_token: true, name: "U1" });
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

  test("removing asks first, and a printer with history stays", async () => {
    const api = workshop();
    api.route("DELETE /api/printers/1", { status: 409, body: { error: "history" } });
    const user = userEvent.setup();
    await openMenu(user);
    await user.click(screen.getByRole("button", { name: "Remove printer" }));
    const dialog = screen.getByRole("alertdialog", { name: "Remove U1?" });
    await user.click(within(dialog).getByRole("button", { name: "Remove printer" }));
    expect((await within(dialog).findByRole("alert")).textContent).toBe(notices.history("U1"));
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

describe("controlling a printer", () => {
  /** A printer whose job and light follow the controls the screen sends. */
  function live(state: Partial<ReturnType<typeof printer>> = {}) {
    let current = printer({ name: "U1", job_state: "printing", job_name: "bracket.gcode", light_on: false, ...state });
    const api = fakeApi({
      "GET /api/printers": () => ({ body: [current] }),
      "GET /api/printer-models": { body: [u1Model] },
      "POST /api/printers/1/controls": (sent) => {
        const control = (sent.body as { control: string }).control;
        const next: Record<string, Partial<typeof current>> = {
          pause: { job_state: "paused" },
          resume: { job_state: "printing" },
          stop: { job_state: "cancelled" },
          light_on: { light_on: true },
          light_off: { light_on: false },
        };
        current = { ...current, ...next[control] };
        return { status: 204 };
      },
    });
    render(<WorkshopScreen />);
    return api;
  }

  test("pausing shows Resume once the printer has paused", async () => {
    live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    expect(await screen.findByRole("button", { name: "Resume" })).toBeTruthy();
  });

  test("stopping asks first, and keeping the print sends nothing", async () => {
    const api = live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    const dialog = screen.getByRole("alertdialog", { name: "Stop the print on U1?" });
    expect(dialog.textContent).toContain("bracket.gcode stops now and cannot be resumed.");
    await user.click(within(dialog).getByRole("button", { name: "Keep printing" }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(api.sent("POST", "/api/printers/1/controls")).toEqual([]);
  });

  test("a confirmed stop ends the job and the controls go away", async () => {
    live();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    await user.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: "Stop print" }));
    expect(await screen.findByText("Failed")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Stop" })).toBeNull();
  });

  test("the light switch turns the light on", async () => {
    live({ job_state: "standby" });
    const user = userEvent.setup();
    await user.click(await screen.findByRole("switch", { name: "Light on U1" }));
    await waitFor(() =>
      expect(screen.getByRole("switch", { name: "Light on U1" }).getAttribute("aria-checked")).toBe("true"),
    );
  });

  test("a stop the printer refuses stays in the dialog and says why", async () => {
    const api = workshop([printer({ name: "U1", job_state: "printing" })]);
    api.route("POST /api/printers/1/controls", { status: 409, body: { error: "refused" } });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Stop" }));
    const dialog = screen.getByRole("alertdialog");
    await user.click(within(dialog).getByRole("button", { name: "Stop print" }));
    expect((await within(dialog).findByRole("alert")).textContent).toBe(notices.controlRefused("U1"));
  });

  test("a printer that does not answer is reported on the workshop", async () => {
    const api = workshop([printer({ name: "U1", job_state: "printing" })]);
    api.route("POST /api/printers/1/controls", { status: 503, body: { error: "unreachable" } });
    const user = userEvent.setup();
    render(<WorkshopScreen />);
    await user.click(await screen.findByRole("button", { name: "Pause" }));
    expect((await screen.findByRole("alert")).textContent).toBe(notices.noAnswer("U1"));
  });
});

describe("Prusa printers in the forms", () => {
  test("a Prusa can be added with its API key", async () => {
    const api = fakeApi({
      "GET /api/printers": { body: [] },
      "GET /api/printer-models": { body: [u1Model, coreOneModel, generic] },
      "POST /api/printers": { status: 201, body: { id: "9" } },
    });
    const user = await openAdd();
    await user.click(await screen.findByRole("combobox", { name: "Printer model" }));
    await user.click(screen.getByRole("option", { name: /Prusa CORE One/ }));
    await user.type(screen.getByLabelText("Printer name"), "Core");
    await user.type(screen.getByLabelText("Address"), "core-one.local");
    await user.type(screen.getByLabelText("API key"), "prusa-key");
    await user.click(screen.getByRole("button", { name: "Connect" }));
    await screen.findByRole("heading", { name: "Printers" });
    expect(api.sent("POST", "/api/printers")[0].body).toEqual({
      model: "prusa-core-one",
      name: "Core",
      address: "core-one.local",
      token: "prusa-key",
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
    await user.click(screen.getByRole("combobox", { name: "Printer model" }));
    expect(screen.getAllByRole("option").map((option) => option.textContent)).toEqual([
      expect.stringContaining("Prusa CORE One"),
    ]);
  });
});
