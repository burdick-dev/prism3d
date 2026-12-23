import { afterEach, expect, test } from "bun:test";
import { fireEvent, within } from "@testing-library/dom";
import { printerFixture } from "../../../fleet-data/__tests__/printer-fixture";
import type { Printer } from "../../../fleet-data/printers";
import { API, cleanCardFixtures, member, mount, settle, status } from "./parity-fixture";

afterEach(cleanCardFixtures);

const MENU = "Actions for Atlas";

test("the open-frame catalog model uses its own drawing without changing the accessible printer name", async () => {
  const printer = printerFixture();
  const { screen } = mount({ ...printer, model: { ...printer.model, drawing: "open-frame" } });
  const card = await screen.findByRole("article", { name: printer.name });
  expect(card.querySelector("svg[data-drawing]")?.getAttribute("data-drawing")).toBe("open-frame");
  expect(within(card).queryByRole("img")).toBeNull();
});

test("Escape closes a card's menu and restores focus to the trigger", async () => {
  const view = mount(printerFixture());
  const trigger = await view.click(MENU);
  const edit = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Edit printer" });
  edit.focus();
  fireEvent.keyDown(edit, { key: "Escape" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("list", { name: MENU })).toBeNull();
  expect(view.doc.activeElement).toBe(trigger);
});

test("moving focus out of Options closes it without taking focus back", async () => {
  const view = mount(printerFixture());
  await view.click(MENU);
  const edit = await view.screen.findByRole<HTMLButtonElement>("button", { name: "Edit printer" });
  edit.focus();
  const outside = view.screen.getByRole<HTMLButtonElement>("button", { name: "Hide details, Atlas" });
  outside.focus();
  await view.card.updateComplete;
  expect(view.screen.queryByRole("list", { name: MENU })).toBeNull();
  expect(view.doc.activeElement).toBe(outside);
});

test("the shared remove action asks the controls publication to confirm and returns focus on cancellation", async () => {
  const view = mount(printerFixture({ job_state: "printing", job_name: "fixture.gcode" }));
  await view.screen.findByRole("button", { name: "Pause" });
  const trigger = await view.click(MENU);
  await view.click("Remove printer");
  const prompt = await view.screen.findByRole("alertdialog", { name: "Remove Atlas?" });
  expect(view.screen.queryByRole("list", { name: MENU })).toBeNull();
  fireEvent.click(within(prompt).getByRole("button", { name: "Cancel" }));
  await settle();
  expect(view.screen.queryByRole("alertdialog")).toBeNull();
  expect(view.doc.activeElement).toBe(trigger);
  expect(view.requests.filter(({ method }) => method === "DELETE")).toEqual([]);
});

const bambu = printerFixture({
  model: { id: "bambu-x1c", name: "Bambu Lab X1 Carbon", description: "", protocol: "bambu", drawing: "enclosed" },
  developer_mode: "off",
  bambu_controls: "manual",
});

test("conclusive Developer Mode Off overrides manual control grants and leads an admin to Edit", async () => {
  const view = mount(bambu);
  const editor = view.observe("printer-editor-open");
  await view.click("Monitoring only · Developer Mode is off");
  expect(editor).toEqual([{ mode: "edit", id: "atlas" }]);
  expect(view.screen.queryByRole("button", { name: /Controls enabled manually/ })).toBeNull();
});

test("an unverified grant is monitoring only without giving a member a way to edit the device", async () => {
  const view = mount(
    printerFixture({ ...bambu, developer_mode: "unverified", bambu_controls: "monitoring_only" }),
    {},
    member(null),
  );
  await view.screen.findByText("Developer Mode not verified");
  expect(view.screen.queryByRole("button", { name: /Monitoring only/ })).toBeNull();
  expect(view.screen.queryByRole("button", { name: MENU })).toBeNull();
});

test("a manual grant is labelled until the server verifies controls", async () => {
  const view = mount(printerFixture({ ...bambu, developer_mode: "unverified", bambu_controls: "manual" }));
  await view.screen.findByRole("button", { name: "Controls enabled manually · Not verified by Prism3D" });
  view.card.printer = printerFixture({ ...bambu, developer_mode: "on", bambu_controls: "verified" });
  await view.card.updateComplete;
  expect(view.screen.queryByRole("button", { name: /Controls enabled manually|Monitoring only/ })).toBeNull();
});

test.each([
  { grants: [], note: "View only · Printer access restricted" },
  { grants: ["atlas"], note: "View only · No verified print owner" },
])("a member cannot act on an observed print without a verified job owner", async ({ grants, note }) => {
  const view = mount(
    printerFixture({ job_state: "printing", job_name: "fixture.gcode", job_progress: 0.2 }),
    {},
    member(grants),
  );
  await view.screen.findByRole("progressbar", { name: "Job progress", value: { now: 20 } });
  expect(view.screen.getByText(note).textContent).toBe(note);
  expect(view.screen.queryByRole("button", { name: "Pause" })).toBeNull();
});

test("a permitted idle member's camera light acts on the shared printer only", async () => {
  const printer = printerFixture({ light_on: false, camera: { kind: "mjpeg", shown: "fixture" } });
  const view = mount(printer, { cameraOpen: true }, member(["atlas"]), async () => status(204));
  const camera = within(await view.screen.findByRole("region", { name: "Atlas camera" }));
  fireEvent.click(camera.getByRole("button", { name: "Light", pressed: false }));
  await settle();
  expect(view.requests.filter(({ method }) => method === "POST")).toEqual([
    { url: `${API}/atlas/controls`, method: "POST", body: { control: "light_on" } },
  ]);
});

test("Cameras shows a shared printer light only when the current member may operate it", async () => {
  const printer = printerFixture({ light_on: true, camera: { kind: "mjpeg", shown: "fixture" } });
  const view = mount(printer, { layout: "cameras", mode: "tile", playback: "pause" }, member(["atlas"]));
  await view.screen.findByRole("button", { name: "Light", pressed: true });
  view.card.access = member([]).access;
  await view.card.updateComplete;
  await settle();
  expect(view.screen.queryByRole("button", { name: "Light" })).toBeNull();
});

test("an offline printer with last-known state does not offer a live camera", async () => {
  const view = mount(
    printerFixture({
      status: "unavailable",
      nozzle_temp: 210,
      offline_since: 1_765_000_000,
      camera: { kind: "mjpeg", shown: "fixture" },
      job_state: "printing",
      job_progress: 0.42,
    }),
  );
  const job = within(await view.screen.findByRole("region", { name: "Job" }));
  expect(job.getByRole("status").textContent?.trim()).toBe(
    `Trying to reconnect · last seen ${new Date(1_765_000_000 * 1_000).toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" })}`,
  );
  expect(view.screen.queryByRole("button", { name: "Camera on Atlas" })).toBeNull();
});

test("a live job's file name feeds the job publication rather than replacing the accessible progress", async () => {
  const job = "enclosure-lid-with-hinges-and-cable-pass-through-v12-final.gcode";
  const printer: Printer = printerFixture({ job_name: job, job_state: "printing", job_progress: 0.64 });
  const view = mount(printer);
  const region = within(await view.screen.findByRole("region", { name: "Job" }));
  expect(region.getByText(job).getAttribute("title")).toBe(job);
  expect(region.getByRole("progressbar", { name: "Job progress", value: { now: 64 } })).not.toBeNull();
});
