import { expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { personalPrinter } from "../../../fleet-data/fleet-printer";
import { api, fixture, printer, settle, status, target } from "./fixture";

test("private facts can collapse independently of the check and never offer heater controls", async () => {
  const host = fixture();
  const source = { ...printer, stale: true, telemetry: { nozzle_diameter_mm: 0.4, firmware: "6.2.0" } };
  const mounted = host.mount("details", source);
  mounted.view.printer = personalPrinter(source, null);
  const section = within(await mounted.screen.findByRole("region", { name: "Prusa Connect details" }));
  expect(section.getAllByRole("definition").map((value) => value.textContent)).toEqual([
    "0.4 mm",
    "6.2.0",
    "Studio account",
    "Loft",
    "Online",
  ]);
  expect(section.queryByRole("button")).toBeNull();
  expect(mounted.screen.getByText("Saved readings ·").textContent?.trim()).toBe("Saved readings ·");
  const refresh = mounted.screen.getByRole("button", { name: "Refresh" });
  mounted.view.detailsVisible = false;
  await mounted.view.updateComplete;
  expect(mounted.screen.queryByRole("region")).toBeNull();
  expect(mounted.screen.getByRole("button", { name: "Refresh" })).toBe(refresh);
  expect(host.calls).toEqual([]);
});

test("manual Refresh checks the exact binding, disables itself while pending, then accepts new facts", async () => {
  const pending = Promise.withResolvers<Response>();
  const host = fixture(() => pending.promise);
  const mounted = host.mount("details");
  await mounted.click("Refresh");
  const busy = await mounted.screen.findByRole<HTMLButtonElement>("button", { name: "Refreshing…" });
  expect(busy.disabled).toBe(true);
  pending.resolve(status(204));
  await mounted.screen.findByRole("button", { name: "Refresh" });
  expect(host.calls.map(({ path, body }) => ({ path, body }))).toEqual([{ path: `${api}/refresh`, body: target }]);
  mounted.view.snapshot = { ...printer, online: false, location: "Workshop" };
  await mounted.view.updateComplete;
  const facts = within(mounted.screen.getByRole("region"));
  expect(facts.getAllByRole("definition").map((value) => value.textContent)).toEqual(["Studio account", "Workshop"]);
});

test("a throttle retains the last check; an expired action asks the fleet to recheck without retrying", async () => {
  let code = 429;
  const host = fixture(() => status(code));
  const mounted = host.mount("details");
  await mounted.click("Refresh");
  expect((await mounted.screen.findByRole("alert")).getAttribute("data-error")).toBe("refresh_failed");
  expect(mounted.screen.getByRole("region")).not.toBeNull();
  code = 401;
  const recheck = Promise.withResolvers<Event>();
  host.doc.body.addEventListener("printers-prusa-recheck", recheck.resolve, { once: true });
  await mounted.click("Refresh");
  expect((await recheck.promise).target).toBe(mounted.view);
  expect(host.calls).toHaveLength(2);
});

test("a late old write cannot dismiss the replacement editor or refresh the old visit", async () => {
  const started = Promise.withResolvers<RequestInit>();
  const pending = Promise.withResolvers<Response>();
  const host = fixture(({ init }) => {
    started.resolve(init);
    return pending.promise;
  });
  const mounted = host.mount("edit");
  await mounted.screen.findByRole("dialog");
  fireEvent.submit(mounted.screen.getByRole("form"));
  const { signal } = await started.promise;
  mounted.view.snapshot = { ...printer, name: "Replacement", revision: "new-revision" };
  await mounted.view.updateComplete;
  expect(signal?.aborted).toBe(true);
  pending.resolve(status(204));
  await settle();
  expect(mounted.screen.getByRole("dialog")).not.toBeNull();
  expect(mounted.screen.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("Replacement");
  expect(mounted.screen.queryByRole("alert")).toBeNull();
});
