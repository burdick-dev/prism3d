import { describe, expect, test } from "bun:test";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { printer, x1cModel } from "../../__tests__/fixtures";
import type { PrinterError } from "../../data/errors";
import { workshopClient } from "../../data/query";
import type { RecoveryAction } from "../../data/recovery";
import { PrinterCard } from "../printer-card";

const path = "/api/printers/recovery-test/recovery";
const offer = "11111111-1111-4111-8111-111111111111";
const next = "22222222-2222-4222-8222-222222222222";
const fault = {
  message: "extrusion.clogged",
  category: "extrusion",
  level: "act",
  place: "job",
  title: "Check filament extrusion",
  detail: "Check the filament path.",
  code: "07FF-8007",
  link: "https://wiki.bambulab.com/en/hms/error-code",
  link_label: "Bambu error-code reference",
} satisfies PrinterError;
const machine = printer({
  id: "recovery-test",
  model: x1cModel,
  status: "connected",
  job_state: "paused",
  job_name: "Bracket.3mf",
  job_started_at: 1680000000,
  bambu_controls: "verified",
  errors: [fault],
});
const actions = { busy: false, onEdit() {}, onRemove() {}, onControl() {}, onStop() {} };
const card = (shown = machine) => <PrinterCard printer={shown} actions={actions} />;
const label = "Retry feeding";
const check = "Check printer now";
const choices = (actions: RecoveryAction[] = ["retry_feeding"], token = offer, code = fault.code) => ({
  state: "offered",
  code,
  offer: token,
  actions,
});
const receipt = (state: string, action: RecoveryAction = "retry_feeding") => ({
  state,
  code: fault.code,
  offer,
  action,
});

async function confirm(name = label) {
  await userEvent.click(await screen.findByRole("button", { name }));
  const box = screen.getByRole("group", { name: `Confirm: ${name}?` });
  await userEvent.click(within(box).getByRole("button", { name }));
}

describe("fault recovery choices", () => {
  test("the paired extrusion actions belong to one error; Cancel and Escape return focus without sending", async () => {
    const api = fakeApi({ [`GET ${path}`]: { body: choices(["retry_feeding", "extruded_continue"]) } });
    render(card());
    const panel = within(screen.getByRole("region", { name: fault.title }));
    const retry = await panel.findByRole("button", { name: label });
    const go = panel.getByRole("button", { name: "Filament extruded — continue" });
    expect(panel.getByRole("link", { name: /Bambu error-code reference/ }).getAttribute("href")).toBe(fault.link);
    expect(panel.getByText(fault.detail)).toBeTruthy();
    expect(panel.getByText("Did filament come out of the nozzle?")).toBeTruthy();

    await userEvent.click(retry);
    expect(document.activeElement).toBe(panel.getByText(`Confirm: ${label}?`));
    expect(panel.getByText(/doesn’t request print resume.*printer can move/)).toBeTruthy();
    await userEvent.keyboard("{Escape}");
    expect(document.activeElement).toBe(retry);

    await userEvent.click(go);
    await userEvent.click(panel.getByRole("button", { name: "Cancel" }));
    expect(document.activeElement).toBe(go);
    expect(api.sent("POST", path)).toEqual([]);
    expect(screen.getAllByRole("button", { name: "Resume" })).toHaveLength(1);
  });

  test("a refill submits exactly its typed action; only a status report confirms resumption", async () => {
    const runout = { ...fault, code: "0700-8011", title: "Filament ran out", message: "filament.ran_out" };
    const report = (state: string) => ({ ...receipt(state, "refill_resume"), code: runout.code });
    let finish: (reply: { body: unknown }) => void = () => {};
    let reading = { body: choices(["refill_resume"], offer, runout.code) as unknown };
    const api = fakeApi({
      [`GET ${path}`]: ({ query }) => (query ? { body: report("resumed") } : reading),
      [`POST ${path}`]: () => new Promise((resolve) => (finish = resolve)),
    });
    const { rerender } = render(card({ ...machine, errors: [runout] }));
    const status = screen.getByRole("status");
    await confirm("Filament replaced — resume");
    expect(screen.queryByRole("button", { name: "Filament replaced — resume" })).toBeNull();
    expect(status.textContent).toMatch(/Sending/);
    expect(api.sent("POST", path).map(({ body }) => body)).toEqual([{ offer, action: "refill_resume" }]);
    reading = { body: report("pending") };
    finish(reading);
    await waitFor(() => expect(status.textContent).toMatch(/Waiting for the printer/));
    expect(screen.getByText("Paused")).toBeTruthy();

    reading = { body: report("resumed") };
    await userEvent.click(screen.getByRole("button", { name: check }));
    rerender(card({ ...machine, job_state: "printing", errors: [] }));
    await waitFor(() => expect(status.textContent).toBe("The printer confirmed the print resumed."));
    expect(screen.getByRole("status")).toBe(status);
    expect(screen.getByText("Printing")).toBeTruthy();
    expect(api.sent("GET", path).map(({ query }) => query)).toContain("?refresh=true");
    expect(api.sent("POST", path)).toHaveLength(1);
  });

  test("an H3C unload fault offers only Retry after fixing and retains the reported guidance", async () => {
    const h3cFault = {
      ...fault,
      code: "0700-801D",
      title: "Filament couldn't unload",
      detail: "Check for broken or stuck filament in the print tool, or a stuck spool. Fix it before retrying.",
    };
    fakeApi({ [`GET ${path}`]: { body: choices(["retry_fixed"], offer, h3cFault.code) } });
    const h3c = { ...x1cModel, id: "bambu-h3c", name: "Bambu Lab H3C" };
    render(card({ ...machine, model: h3c, errors: [h3cFault] }));
    const panel = within(screen.getByRole("region", { name: h3cFault.title }));
    await userEvent.click(await panel.findByRole("button", { name: "Retry after fixing" }));
    expect(panel.getByText(h3cFault.detail)).toBeTruthy();
    expect(panel.getByText(/Fix the reported problem before confirming.*Keep hands clear/)).toBeTruthy();
    expect(panel.queryByText("Did filament come out of the nozzle?")).toBeNull();
  });
});

describe("ineligible or uncertain recovery", () => {
  test.each([503, "lost"] as const)(
    "uncertain POST (%s) only allows checking, including after a reload",
    async (failure) => {
      let read = choices();
      const api = fakeApi({
        [`GET ${path}`]: () => ({ body: read }),
        [`POST ${path}`]: () => {
          if (failure === "lost") throw new TypeError("network connection lost");
          return { status: failure };
        },
      });
      const first = render(card());
      await confirm();
      expect(await screen.findByRole("button", { name: check })).toBeTruthy();
      expect(screen.getByRole("status").textContent).toContain("not confirmed");
      await userEvent.click(screen.getByRole("button", { name: check }));
      expect(screen.queryByRole("button", { name: label })).toBeNull();

      first.unmount();
      workshopClient.clear(); // Simulate a fresh page in the same tab.
      render(card());
      await userEvent.click(await screen.findByRole("button", { name: check }));
      expect(api.sent("GET", path).some(({ query }) => query === "?refresh=true")).toBe(true);
      expect(screen.queryByRole("button", { name: label })).toBeNull();
      expect(api.sent("POST", path)).toHaveLength(1);

      read = choices(["retry_feeding"], next);
      await userEvent.click(await screen.findByRole("button", { name: check }));
      expect(await screen.findByRole("button", { name: label })).toBeTruthy();
      expect(screen.queryByRole("button", { name: check })).toBeNull();
    },
  );

  test("a 409 says nothing was sent and an explicit check cannot revive the stale offer", async () => {
    fakeApi({ [`GET ${path}`]: { body: choices() }, [`POST ${path}`]: { status: 409 } });
    render(card());
    await confirm();
    await waitFor(() => expect(screen.getByRole("status").textContent).toContain("No request was sent to the printer"));
    await userEvent.click(screen.getByRole("button", { name: check }));
    expect(screen.queryByRole("button", { name: label })).toBeNull();
  });

  test.each([401, 403])("a GET %s leaves the original fault and help without recovery noise", async (status) => {
    let requested = false;
    const api = fakeApi({
      [`GET ${path}`]: () => {
        requested = true;
        return { status };
      },
    });
    render(card());
    await waitFor(() => expect(requested).toBe(true));
    const panel = within(screen.getByRole("region", { name: fault.title }));
    expect(panel.getByText(fault.detail)).toBeTruthy();
    expect(panel.getByRole("link", { name: /Bambu error-code reference/ })).toBeTruthy();
    expect(panel.queryByRole("button")).toBeNull();
    expect(screen.getByRole("status").textContent).toBe(`Act: ${fault.title}`);
    expect(api.navigations()).toEqual([]);
  });
});

describe("recovery eligibility", () => {
  test("a mismatched offer never attaches to a primary job error or duplicates the panel", async () => {
    let requested = false;
    fakeApi({
      [`GET ${path}`]: () => {
        requested = true;
        return { body: choices(["refill_resume"], offer, "0700-8011") };
      },
    });
    const slotFault = { ...fault, place: "slot", title: "Filament ran out", code: "HMS 0700-2100-0002-0007" } as const;
    render(card({ ...machine, errors: [slotFault, fault] }));
    await waitFor(() => expect(requested).toBe(true));
    expect(screen.getAllByRole("region", { name: fault.title })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Filament replaced — resume" })).toBeNull();
  });

  test("unrelated printers and an HMS-only error never request recovery", () => {
    const api = fakeApi({ [`GET ${path}`]: { body: choices() } });
    const { rerender } = render(card({ ...machine, job_state: "printing" }));
    rerender(card({ ...machine, errors: [{ ...fault, code: "HMS 0700-2100-0002-0007" }] }));
    rerender(card({ ...machine, model: printer().model }));
    expect(api.sent("GET", path)).toEqual([]);
  });
});

describe("recovery telemetry", () => {
  test("a failed explicit check preserves the uncertainty and the next check can report a changed state", async () => {
    let failed = true;
    const api = fakeApi({
      [`GET ${path}`]: ({ query }) => {
        if (!query) return { body: choices() };
        return failed ? { status: 503 } : { body: receipt("changed") };
      },
      [`POST ${path}`]: { body: receipt("not_confirmed") },
    });
    render(card());
    await confirm();
    await userEvent.click(await screen.findByRole("button", { name: check }));
    const status = screen.getByRole("status");
    await waitFor(() => expect(status.textContent).toContain("Printer status could not be read"));
    expect(status.textContent).toContain("not confirmed");
    failed = false;
    await userEvent.click(screen.getByRole("button", { name: check }));
    await waitFor(() => expect(status.textContent).toContain("printer’s state changed"));
    expect(screen.queryByRole("button", { name: label })).toBeNull();
    expect(api.sent("POST", path)).toHaveLength(1);
  });

  test("a rejection does not restore the option unless the server offers it again", async () => {
    let reading = choices();
    fakeApi({
      [`GET ${path}`]: () => ({ body: reading }),
      [`POST ${path}`]: { body: receipt("rejected") },
    });
    render(card());
    await confirm();
    await waitFor(() => expect(screen.getByRole("status").textContent).toContain("printer rejected"));
    expect(screen.queryByRole("button", { name: label })).toBeNull();
    reading = choices(["retry_feeding"], next);
    expect(await screen.findByRole("button", { name: label }, { timeout: 7000 })).toBeTruthy();
  }, 8000);

  test("a POST 403 removes recovery controls and leaves the error and general controls", async () => {
    fakeApi({ [`GET ${path}`]: { body: choices() }, [`POST ${path}`]: { status: 403 } });
    render(card());
    await confirm();
    const panel = within(screen.getByRole("region", { name: fault.title }));
    await waitFor(() => expect(screen.getByRole("status").textContent).toBe(`Act: ${fault.title}`));
    expect(panel.queryByRole("button")).toBeNull();
    expect(screen.getByRole("button", { name: "Resume" })).toBeTruthy();
  });
});
