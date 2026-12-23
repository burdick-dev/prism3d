import { expect, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { fixture, member, status } from "../../../settings/__tests__/fixture";
import { element } from "../streaming-overlays";

const path = "/api/printers/overlay-tokens";
const printer = {
  id: "one",
  name: "Bench One",
  model: { name: "XL" },
  camera: { kind: "mjpeg", shown: "Studio camera" },
  overlay_revision: ["connection", "camera", "still", "discovery"],
  job_state: "printing",
  job_name: "/private/gadget.3mf",
  job_progress: 0.62,
};
const fleet = () => Response.json([printer]);
const saved = {
  id: "token-one",
  printer_id: "one",
  label: "Broadcast",
  expires_at: Number.MAX_SAFE_INTEGER,
  revoked: false,
};
const mount = (routes: Parameters<typeof fixture>[2], input?: Parameters<typeof fixture>[3]) =>
  fixture("printers-streaming-overlays", element, routes, input);

test("an inactive screen or a member does not start an admin's fleet or token requests", async () => {
  const view = mount({ "GET /api/printers": fleet }, { visible: false });
  await view.element.updateComplete;
  expect(view.calls).toEqual([]);
  view.runtime.setSession(member);
  view.element.settings = { ...view.settings, session: member, visible: true };
  await view.element.updateComplete;
  expect(view.calls).toEqual([]);
  expect(view.screen.queryByRole("heading", { name: "Streaming overlays" })).toBeNull();
});

test("the builder confirms the selected details and expiry before showing a bearer link once", async () => {
  const view = mount({
    "GET /api/printers": fleet,
    [`POST ${path}`]: () => Response.json({ id: "token-one", token: "fixture-token" }, { status: 201 }),
    [`GET ${path}`]: () => Response.json({ tokens: [saved] }),
  });
  const create = await view.screen.findByRole("button", { name: "Create OBS link" });
  expect(view.screen.queryByText("gadget.3mf")).toBeNull();
  expect(view.screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  fireEvent.click(view.screen.getByRole("checkbox", { name: "Include camera video" }));
  fireEvent.click(view.screen.getByRole("checkbox", { name: "File name" }));
  fireEvent.click(view.screen.getByRole("button", { name: "Portrait" }));
  expect(await view.screen.findByText("gadget.3mf")).toBeTruthy();
  fireEvent.click(create);
  const dialog = within(await view.screen.findByRole("dialog", { name: "Create OBS link" }));
  expect(dialog.getByText("Bench One · 1080 × 1920 · 5 fps")).toBeTruthy();
  expect(dialog.queryByText(/Camera video/)).toBeNull();
  expect(view.sent(`POST ${path}`)).toEqual([]);
  fireEvent.input(dialog.getByRole("textbox", { name: "Label" }), { target: { value: " Broadcast " } });
  fireEvent.change(dialog.getByRole("combobox", { name: "Expires after" }), { target: { value: "1" } });
  const issue = dialog.getByRole<HTMLButtonElement>("button", { name: "Create link" });
  await waitFor(() => expect(issue.disabled).toBe(false));
  if (!issue.form) throw new Error("Create link should submit the scope form");
  fireEvent.submit(issue.form);
  const url = new URL((await view.screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" })).value);
  expect(url.pathname).toBe("/overlay");
  expect(url.searchParams.get("layout")).toBe("portrait");
  expect(url.hash).toBe("#fixture-token");
  expect(view.sent(`POST ${path}`)).toEqual([
    {
      printer_id: "one",
      revision: printer.overlay_revision,
      label: "Broadcast",
      video: false,
      fields: ["name", "status", "progress", "layers", "left", "nozzle", "bed", "file"],
      lifetime_hours: 1,
    },
  ]);
  fireEvent.click(view.screen.getByRole("tab", { name: "Overlay tokens" }));
  await view.screen.findByText("Broadcast");
  expect(view.screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
  expect(view.screen.queryByRole("link", { name: "Open overlay" })).toBeNull();
});

test("a changed source refuses repeat creation until the draft is rechecked", async () => {
  const view = mount({ "GET /api/printers": fleet, [`POST ${path}`]: () => status(409) });
  fireEvent.click(await view.screen.findByRole("button", { name: "Create OBS link" }));
  const dialog = within(await view.screen.findByRole("dialog", { name: "Create OBS link" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Label" }), { target: { value: "Studio" } });
  const issue = dialog.getByRole<HTMLButtonElement>("button", { name: "Create link" });
  await waitFor(() => expect(issue.disabled).toBe(false));
  if (!issue.form) throw new Error("Create link should submit the scope form");
  fireEvent.submit(issue.form);
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("printer_changed");
  expect(issue.disabled).toBe(true);
  expect(view.sent(`POST ${path}`)).toHaveLength(1);
  expect(view.screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
});

test("keyboard moves to tokens; a confirmed revocation may be retried on failure", async () => {
  const view = mount({
    "GET /api/printers": fleet,
    [`GET ${path}`]: () => Response.json({ tokens: [saved] }),
    [`DELETE ${path}/${saved.id}`]: () => status(503),
  });
  const builder = await view.screen.findByRole("tab", { name: "Overlay builder" });
  fireEvent.keyDown(builder, { key: "ArrowRight" });
  const revoke = await view.screen.findByRole("button", { name: "Revoke Broadcast" });
  expect(view.document.activeElement === view.screen.getByRole("tab", { name: "Overlay tokens" })).toBe(true);
  fireEvent.click(revoke);
  const dialog = within(await view.screen.findByRole("dialog", { name: "Revoke overlay token?" }));
  expect(view.sent(`DELETE ${path}/${saved.id}`)).toHaveLength(0);
  fireEvent.click(dialog.getByRole("button", { name: "Revoke link" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("revoke_failed");
  view.route(`DELETE ${path}/${saved.id}`, () => status(204));
  view.route(`GET ${path}`, () => Response.json({ tokens: [{ ...saved, revoked: true }] }));
  fireEvent.click(dialog.getByRole("button", { name: "Revoke link" }));
  await view.screen.findByText("Bench One · Revoked");
  await waitFor(() => expect(view.screen.queryByRole("dialog")).toBeNull());
  expect(view.screen.queryByRole("button", { name: "Revoke Broadcast" })).toBeNull();
});

test("private Buddy cameras cannot enter the preview or confirmed sharing scope", async () => {
  const view = mount({
    "GET /api/printers": () =>
      Response.json([{ ...printer, camera: { ...printer.camera, buddy: { printerId: "private" } } }]),
  });
  const video = await view.screen.findByRole<HTMLInputElement>("checkbox", { name: "Include camera video" });
  expect(video.checked).toBe(false);
  expect(video.disabled).toBe(true);
  expect(view.screen.queryByRole("button", { name: "Show preview" })).toBeNull();
  fireEvent.click(view.screen.getByRole("button", { name: "Create OBS link" }));
  const dialog = within(await view.screen.findByRole("dialog", { name: "Create OBS link" }));
  expect(dialog.queryByText(/Camera video/)).toBeNull();
});
