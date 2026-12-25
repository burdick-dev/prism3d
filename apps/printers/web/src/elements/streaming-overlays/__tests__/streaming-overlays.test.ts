import { expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import { printerFixture } from "../../../fleet-data/__tests__/printer-fixture";
import { noDetails } from "../../../fleet-data/details";
import type { Printer } from "../../../fleet-data/printers";
import { fixture, member, settle, status } from "../../../settings/__tests__/fixture";
import { element } from "../streaming-overlays";

const path = "/api/printers/overlay-tokens";
const fleetRoute = "GET /api/printers/";
const defaultFields = ["name", "status", "progress", "layers", "left", "nozzle", "bed"];
const defaultScope = "Printer name · Status · Progress bar · Layers · Time left · Nozzle · Bed";
const printer = printerFixture({
  id: "one",
  name: "Bench One",
  camera: { kind: "mjpeg", shown: "Studio camera" },
  overlay_revision: ["connection", "camera", "still", "discovery"],
  job_state: "printing",
  job_name: "/private/gadget.3mf",
  job_progress: 0.62,
});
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
const created = () => Response.json({ id: saved.id, token: "fixture-token" }, { status: 201 });

async function draftLink(view: ReturnType<typeof mount>, label: string) {
  fireEvent.click(await view.screen.findByRole("button", { name: "Create OBS link" }));
  const dialog = within(await view.screen.findByRole("dialog", { name: "Create OBS link" }));
  fireEvent.input(dialog.getByRole("textbox", { name: "Label" }), { target: { value: label } });
  const issue = dialog.getByRole<HTMLButtonElement>("button", { name: "Create link" });
  await waitFor(() => expect(issue.disabled).toBe(false));
  const form = issue.form;
  if (!form) throw new Error("Create link must belong to its confirmation form");
  return { dialog, form, issue };
}

test("overlay card Help uses article IDs, never the one-time browser URL", async () => {
  const view = mount({
    [fleetRoute]: fleet,
    [`POST ${path}`]: created,
    [`GET ${path}`]: () => Response.json({ tokens: [saved] }),
  });
  const entries: unknown[] = [];
  view.element.addEventListener("learn-more", (event) => {
    if (event instanceof CustomEvent) entries.push(event.detail);
  });
  const { form } = await draftLink(view, "Studio");
  fireEvent.submit(form);
  await view.screen.findByRole("textbox", { name: "OBS URL" });
  for (const name of ["Source", "Shared details", "Appearance", "Preview", "Browser source"]) {
    const card = within(view.screen.getByRole("region", { name }));
    fireEvent.click(card.getByRole("button", { name: "Learn more" }));
  }
  fireEvent.click(view.screen.getByRole("tab", { name: "Overlay tokens" }));
  const tokens = within(await view.screen.findByRole("region", { name: "Overlay tokens" }));
  fireEvent.click(tokens.getByRole("button", { name: "Learn more" }));
  expect(entries).toEqual([
    "printers.overlay-source",
    "printers.overlay-details",
    "printers.overlay-appearance",
    "printers.overlay-preview",
    "printers.overlay-browser-source",
    "printers.overlay-tokens",
  ]);
});

test.each(["overlay-tokens", "overlay-browser-source"])(
  "the %s bookmark opens revocation, not link creation",
  async (hash) => {
    const view = mount(
      { [fleetRoute]: fleet, [`GET ${path}`]: () => Response.json({ tokens: [saved] }) },
      { returnUrl: new URL(`https://fixture.invalid/settings#${hash}`) },
    );
    await view.screen.findByRole("button", { name: "Revoke Broadcast" });
    expect(view.screen.getByRole("tab", { name: "Overlay tokens" }).getAttribute("aria-selected")).toBe("true");
    expect(view.screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
    expect(view.sent(`POST ${path}`)).toEqual([]);
    view.element.settings = {
      ...view.settings,
      returnUrl: new URL("https://fixture.invalid/settings#overlay-preview"),
    };
    await view.screen.findByRole("region", { name: "Preview" });
    expect(view.screen.getByRole("tab", { name: "Overlay builder" }).getAttribute("aria-selected")).toBe("true");
  },
);

test("an inactive screen or a member does not start an admin's fleet or token requests", async () => {
  const view = mount({ [fleetRoute]: fleet }, { visible: false });
  await view.element.updateComplete;
  expect(view.calls).toEqual([]);
  view.runtime.setSession(member);
  view.element.settings = { ...view.settings, session: member, visible: true };
  await view.element.updateComplete;
  expect(view.calls).toEqual([]);
  expect(view.screen.queryByRole("heading", { name: "Streaming overlays" })).toBeNull();
});

test("live printer notices update the overlay builder without re-reading the fleet", async () => {
  const view = mount({ [fleetRoute]: fleet });
  const first = await view.screen.findByRole("progressbar");
  expect(first.getAttribute("aria-valuenow")).toBe("62");
  const source = view.streams[0];
  if (!source) throw new Error("The builder should follow the Printers change stream");
  expect(source.url).toBe("/api/printers/events");
  source.dispatchEvent(new Event("open"));
  await waitFor(() => expect(view.sent(fleetRoute)).toHaveLength(2));
  await settle();

  source.dispatchEvent(new MessageEvent("printer", { data: "[" }));
  source.dispatchEvent(new MessageEvent("printer", { data: JSON.stringify({ ...printer, job_progress: "99%" }) }));
  source.dispatchEvent(new MessageEvent("removed", { data: JSON.stringify({ id: 42 }) }));
  await settle();
  expect(view.screen.getByRole("progressbar").getAttribute("aria-valuenow")).toBe("62");
  expect(view.sent(fleetRoute)).toHaveLength(2);

  source.dispatchEvent(new MessageEvent("printer", { data: JSON.stringify({ ...printer, job_progress: 0.64 }) }));
  await view.screen.findByRole("progressbar", { value: { now: 64 } });
  source.dispatchEvent(new MessageEvent("removed", { data: JSON.stringify({ id: printer.id }) }));
  await view.screen.findByText("Add a printer to create an overlay.");
  expect(view.sent(fleetRoute)).toHaveLength(2);

  view.element.settings = { ...view.settings, visible: false };
  await view.element.updateComplete;
  expect(source.closed).toBe(true);
});

test("the builder confirms the selected details and expiry before showing a bearer link once", async () => {
  const view = mount({
    [fleetRoute]: fleet,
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
  expect(dialog.getByText(`${defaultScope} · File name. No controls or other printers.`)).toBeDefined();
  expect(view.sent(`POST ${path}`)).toEqual([]);
  fireEvent.input(dialog.getByRole("textbox", { name: "Label" }), { target: { value: " Broadcast " } });
  fireEvent.change(dialog.getByRole("combobox", { name: "Expires after" }), { target: { value: "1" } });
  const issue = dialog.getByRole<HTMLButtonElement>("button", { name: "Create link" });
  await waitFor(() => expect(issue.disabled).toBe(false));
  if (!issue.form) throw new Error("Create link should submit the scope form");
  fireEvent.submit(issue.form);
  const url = new URL((await view.screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" })).value);
  expect(url.origin).toBe(view.settings.returnUrl.origin);
  expect(url.pathname).toBe("/overlay");
  expect(url.searchParams.get("layout")).toBe("portrait");
  expect(url.searchParams.get("video")).toBe("0");
  expect(url.searchParams.get("fields")).toBe([...defaultFields, "file"].join(","));
  expect(url.hash).toBe("#fixture-token");
  expect(view.screen.getByRole("link", { name: "Open overlay" }).getAttribute("href")).toBe(url.href);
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
  const view = mount({ [fleetRoute]: fleet, [`POST ${path}`]: () => status(409) });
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
  const backup = { ...saved, id: "backup", label: "Backup broadcast" };
  const view = mount({
    [fleetRoute]: fleet,
    [`GET ${path}`]: () => Response.json({ tokens: [saved, backup] }),
    [`DELETE ${path}/${saved.id}`]: () => status(503),
  });
  const builder = await view.screen.findByRole("tab", { name: "Overlay builder" });
  fireEvent.keyDown(builder, { key: "ArrowRight" });
  const revoke = await view.screen.findByRole("button", { name: "Revoke Broadcast" });
  expect(view.document.activeElement === view.screen.getByRole("tab", { name: "Overlay tokens" })).toBe(true);
  const confirm = () =>
    view.screen.findByRole("alertdialog", {
      name: "Revoke overlay token?",
      description: "Stop sharing Bench One through “Broadcast”? Existing viewers will lose access.",
    });
  fireEvent.click(revoke);
  fireEvent.click(within(await confirm()).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(view.screen.queryByRole("alertdialog")).toBeNull());
  expect(view.sent(`DELETE ${path}/${saved.id}`)).toEqual([]);
  fireEvent.click(revoke);
  const dialog = within(await confirm());
  fireEvent.click(dialog.getByRole("button", { name: "Revoke link" }));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("revoke_failed");
  view.route(`DELETE ${path}/${saved.id}`, () => status(204));
  view.route(`GET ${path}`, () => Response.json({ tokens: [{ ...saved, revoked: true }, backup] }));
  fireEvent.click(dialog.getByRole("button", { name: "Revoke link" }));
  await view.screen.findByText("Bench One · Revoked");
  await waitFor(() => expect(view.screen.queryByRole("alertdialog")).toBeNull());
  expect(view.screen.queryByRole("button", { name: "Revoke Broadcast" })).toBeNull();
  expect(view.screen.getByRole("button", { name: "Revoke Backup broadcast" })).toBeDefined();
  expect(view.sent(`DELETE ${path}/${backup.id}`)).toEqual([]);
});

const privateCamera = () =>
  mount({
    [fleetRoute]: () =>
      Response.json([
        {
          ...printer,
          camera: { kind: "mjpeg", shown: "Private", buddy: { printerId: "private", cameraId: "private-camera" } },
        },
      ]),
    [`POST ${path}`]: created,
  });

test("private Buddy cameras cannot enter the preview or confirmed sharing scope", async () => {
  const view = privateCamera();
  const video = await view.screen.findByRole<HTMLInputElement>("checkbox", { name: "Include camera video" });
  expect(video.checked).toBe(false);
  expect(video.disabled).toBe(true);
  expect(view.screen.queryByRole("button", { name: "Show preview" })).toBeNull();
  const review = await draftLink(view, "Status");
  expect(review.dialog.getByText("Anyone with the link can see")).toBeDefined();
  expect(review.dialog.getByText(`${defaultScope}. No controls or other printers.`)).toBeDefined();
  fireEvent.click(review.dialog.getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(view.screen.queryByRole("dialog")).toBeNull());
  expect(view.sent(`POST ${path}`)).toEqual([]);
});

test("confirming an overlay on a private camera sends only the selected telemetry scope", async () => {
  const view = privateCamera();
  const confirmed = await draftLink(view, "Status");
  fireEvent.submit(confirmed.form);
  const url = new URL((await view.screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" })).value);
  expect(url.searchParams.get("video")).toBe("0");
  expect(view.sent(`POST ${path}`)).toEqual([
    {
      printer_id: printer.id,
      revision: printer.overlay_revision,
      label: "Status",
      fields: defaultFields,
      video: false,
      lifetime_hours: 24,
    },
  ]);
});

test("an unavailable Printers app leaves the section empty and does not read the fleet", async () => {
  const view = mount({ [fleetRoute]: fleet }, { installed: [] });
  await view.element.updateComplete;
  expect(view.screen.queryByRole("tablist")).toBeNull();
  expect(view.calls).toEqual([]);
});

test("fleet failure can be retried and an empty fleet has no builder actions", async () => {
  const queued = Promise.withResolvers<Response>();
  const view = mount({ [fleetRoute]: () => queued.promise });
  await view.screen.findByRole("status");
  queued.resolve(status(503));
  await view.screen.findByRole("alert");
  expect(view.screen.queryByRole("button", { name: "Create OBS link" })).toBeNull();

  view.route(fleetRoute, () => Response.json([]));
  fireEvent.click(view.screen.getByRole("button", { name: "Try again" }));
  await view.screen.findByRole("status");
  expect(view.screen.queryByRole("alert")).toBeNull();
  expect(view.screen.queryByRole("combobox", { name: "Printer" })).toBeNull();
});

test("an expired admin session prompts sign-in without exposing the builder", async () => {
  const queued = Promise.withResolvers<Response>();
  const view = mount({ [fleetRoute]: () => queued.promise });
  const location = view.document.defaultView?.location;
  if (!location) throw new Error("Expected a fixture location");
  const signIn = spyOn(location, "assign").mockImplementation(() => {});
  try {
    queued.resolve(status(401));
    await view.screen.findByRole("alert");
    const [next] = signIn.mock.calls[0] ?? [];
    if (typeof next !== "string") throw new Error("Expected a sign-in redirect");
    expect(new URL(next, "https://fixture.invalid").pathname).toBe("/login");
    expect(view.screen.queryByRole("button", { name: "Create OBS link" })).toBeNull();
  } finally {
    signIn.mockRestore();
  }
});

test("the Settings breadcrumb uses the section's ingress-aware navigation", async () => {
  const view = mount({ [`GET /ingress/fixture${fleetRoute.slice(4)}`]: fleet }, { ingressPath: "/ingress/fixture" });
  const back = await view.screen.findByRole<HTMLAnchorElement>("link", { name: "Printers" });
  const href = "/ingress/fixture/settings?category=printers";
  expect(back.getAttribute("href")).toBe(href);
  expect(fireEvent.click(back)).toBe(false);
  expect(view.navigations).toEqual([href]);
});

test("tokens can be retried after a read failure without exposing revocation for expired links", async () => {
  const view = mount({
    [fleetRoute]: fleet,
    [`GET ${path}`]: () => status(503),
  });
  fireEvent.click(await view.screen.findByRole("tab", { name: "Overlay tokens" }));
  expect((await view.screen.findByRole("alert")).getAttribute("data-error")).toBe("read_failed");
  view.route(`GET ${path}`, () =>
    Response.json({
      tokens: [saved, { ...saved, label: "Old link", printer_id: "removed", expires_at: 0 }],
    }),
  );
  fireEvent.click(view.screen.getByRole("button", { name: "Try again" }));
  await view.screen.findByRole("button", { name: "Revoke Broadcast" });
  expect(view.screen.getAllByRole("article")).toHaveLength(2);
  expect(view.screen.queryByRole("alert")).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Revoke Old link" })).toBeNull();
});

test("keyboard tabs use roving focus, preserve the draft, and New overlay resets it", async () => {
  const view = mount({ [fleetRoute]: fleet, [`GET ${path}`]: () => Response.json({ tokens: [] }) });
  const portrait = await view.screen.findByRole("button", { name: "Portrait" });
  fireEvent.click(portrait);

  const builder = view.screen.getByRole("tab", { name: "Overlay builder" });
  const tokens = view.screen.getByRole("tab", { name: "Overlay tokens" });
  expect(fireEvent.keyDown(builder, { key: "a" })).toBe(true);
  expect(fireEvent.keyDown(builder, { key: "End" })).toBe(false);
  await view.screen.findByRole("tabpanel", { name: "Overlay tokens" });
  expect(tokens.getAttribute("tabindex")).toBe("0");
  expect(builder.getAttribute("tabindex")).toBe("-1");
  expect(view.document.activeElement).toBe(tokens);

  fireEvent.keyDown(tokens, { key: "Home" });
  expect((await view.screen.findByRole("button", { name: "Portrait" })).getAttribute("aria-pressed")).toBe("true");
  expect(view.document.activeElement).toBe(builder);
  fireEvent.keyDown(builder, { key: "ArrowLeft" });
  fireEvent.click(await view.screen.findByRole("button", { name: "New overlay" }));
  expect((await view.screen.findByRole("button", { name: "Landscape" })).getAttribute("aria-pressed")).toBe("true");
  expect(view.document.activeElement).toBe(builder);
});

test("unconfirmed creation leaves the draft editable and does not reveal a URL", async () => {
  const queued = Promise.withResolvers<Response>();
  const view = mount({ [fleetRoute]: fleet, [`POST ${path}`]: () => queued.promise });
  const { dialog, form, issue } = await draftLink(view, "Retry label");
  fireEvent.submit(form);
  await waitFor(() => expect(issue.disabled).toBe(true));
  expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Label" }).disabled).toBe(true);
  expect(dialog.getByRole<HTMLButtonElement>("button", { name: "Cancel" }).disabled).toBe(true);
  fireEvent.submit(form);
  queued.resolve(status(503));
  expect((await dialog.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  expect(view.sent(`POST ${path}`)).toHaveLength(1);
  expect(dialog.getByRole<HTMLInputElement>("textbox", { name: "Label" }).value).toBe("Retry label");
  expect(issue.disabled).toBe(false);
  expect(view.screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
});

test("a link returned after leaving the section cannot reveal its bearer URL on a later visit", async () => {
  const queued = Promise.withResolvers<Response>();
  const view = mount({ [fleetRoute]: fleet, [`POST ${path}`]: () => queued.promise });
  const { form, issue } = await draftLink(view, "Hidden link");
  fireEvent.submit(form);
  await waitFor(() => expect(issue.disabled).toBe(true));
  view.element.settings = { ...view.settings, visible: false };
  await view.element.updateComplete;
  expect(view.screen.queryByRole("tabpanel")).toBeNull();

  queued.resolve(created());
  await settle();
  view.element.settings = view.settings;
  await view.screen.findByRole("button", { name: "Create OBS link" });
  expect(view.screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
  expect(view.screen.queryByRole("dialog")).toBeNull();
});

test("dismissing the confirmation returns focus without issuing a link", async () => {
  const view = mount({ [fleetRoute]: fleet, [`POST ${path}`]: created });
  const opener = await view.screen.findByRole("button", { name: "Create OBS link" });
  fireEvent.click(opener);
  const dialog = await view.screen.findByRole("dialog", { name: "Create OBS link" });
  fireEvent(dialog, new Event("cancel", { cancelable: true }));
  await view.element.updateComplete;
  expect(view.screen.queryByRole("dialog")).toBeNull();
  expect(view.document.activeElement).toBe(opener);
  expect(view.sent(`POST ${path}`)).toEqual([]);
});

test("copy puts only the issued URL on the clipboard, and Done dismisses it", async () => {
  const view = mount({ [fleetRoute]: fleet, [`POST ${path}`]: created });
  const { form } = await draftLink(view, "Clipboard fixture");
  fireEvent.submit(form);
  const url = await view.screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" });
  const clipboard = view.document.defaultView?.navigator.clipboard;
  if (!clipboard) throw new Error("Expected a fixture clipboard");
  fireEvent.click(view.screen.getByRole("button", { name: "Copy URL" }));
  await view.screen.findByRole("status");
  expect(await clipboard.readText()).toBe(url.value);
  fireEvent.click(view.screen.getByRole("button", { name: "Done" }));
  await view.element.updateComplete;
  expect(view.screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
});

test("a denied clipboard write focuses and selects the issued URL", async () => {
  const view = mount({ [fleetRoute]: fleet, [`POST ${path}`]: created });
  const { form } = await draftLink(view, "Clipboard denied");
  fireEvent.submit(form);
  const url = await view.screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" });
  const clipboard = view.document.defaultView?.navigator.clipboard;
  if (!clipboard) throw new Error("Expected a fixture clipboard");
  const write = spyOn(clipboard, "writeText").mockRejectedValue(new Error("Clipboard denied"));
  try {
    fireEvent.click(view.screen.getByRole("button", { name: "Copy URL" }));
    await view.screen.findByRole("status");
    expect(view.document.activeElement).toBe(url);
    expect(url.selectionStart).toBe(0);
    expect(url.selectionEnd).toBe(url.value.length);
  } finally {
    write.mockRestore();
  }
});

function previewFixture(printers: Printer[] = [printer]) {
  const view = mount({ [fleetRoute]: () => Response.json(printers) });
  // Happy DOM does not load images; deliver load and error events explicitly on the preview surface.
  const base = view.document.createElement("base");
  base.href = "https://fixture.invalid/";
  view.document.head.append(base);
  return view;
}

test("live preview is opt-in, follows View output, and stops when video is turned off", async () => {
  const view = previewFixture();
  const show = await view.screen.findByRole("button", { name: "Show preview" });
  expect(view.screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  fireEvent.click(show);
  const inline = await view.screen.findByRole<HTMLImageElement>("img", { name: "Live camera" });
  expect(new URL(inline.src).pathname).toBe("/api/printers/one/camera/mjpeg");
  fireEvent.load(inline);
  await view.element.updateComplete;
  expect(view.screen.queryByRole("status")).toBeNull();

  fireEvent.click(view.screen.getByRole("button", { name: "View output" }));
  const dialog = within(await view.screen.findByRole("dialog", { name: "View output" }));
  expect(await dialog.findByRole("img", { name: "Live camera" })).not.toBe(inline);
  expect(inline.isConnected).toBe(false);
  fireEvent.click(dialog.getByRole("button", { name: "Close" }));
  await view.screen.findByRole("img", { name: "Live camera" });
  fireEvent.click(view.screen.getByRole("checkbox", { name: "Include camera video" }));
  await view.element.updateComplete;
  expect(view.screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Show preview" })).toBeNull();
});

test("preview can recover from a camera error; choosing another printer never starts its camera", async () => {
  const view = previewFixture([printer, { ...printer, id: "two", name: "Bench Two", camera: null }]);
  fireEvent.click(await view.screen.findByRole("button", { name: "Show preview" }));
  const broken = await view.screen.findByRole("img", { name: "Live camera" });
  fireEvent.error(broken);
  await view.screen.findByRole("alert");
  fireEvent.click(view.screen.getByRole("button", { name: "Try again" }));
  const replacement = await view.screen.findByRole("img", { name: "Live camera" });
  expect(replacement).not.toBe(broken);
  fireEvent.load(replacement);
  await view.element.updateComplete;
  expect(view.screen.queryByRole("alert")).toBeNull();

  fireEvent.change(view.screen.getByRole("combobox", { name: "Printer" }), { target: { value: "two" } });
  await view.element.updateComplete;
  expect(view.screen.getByRole<HTMLInputElement>("checkbox", { name: "Include camera video" }).disabled).toBe(true);
  expect(view.screen.queryByRole("img", { name: "Live camera" })).toBeNull();
  expect(replacement.isConnected).toBe(false);
});

test("a video-only source stops preview when hidden and requires a shared detail when video is off", async () => {
  const view = previewFixture();
  await view.screen.findByRole("button", { name: "Show preview" });
  const video = view.screen.getByRole<HTMLInputElement>("checkbox", { name: "Include camera video" });
  const logo = view.screen.getByRole<HTMLInputElement>("checkbox", { name: "Show Prism3D logo" });
  for (const checkbox of view.screen.getAllByRole<HTMLInputElement>("checkbox")) {
    if (checkbox.checked && checkbox !== video && checkbox !== logo) {
      fireEvent.click(checkbox);
      await view.element.updateComplete;
    }
  }
  fireEvent.click(view.screen.getByRole("button", { name: "Show preview" }));
  const running = await view.screen.findByRole("img", { name: "Live camera" });
  fireEvent.click(view.screen.getByRole("button", { name: "Hide preview" }));
  await view.element.updateComplete;
  expect(running.isConnected).toBe(false);

  const create = view.screen.getByRole<HTMLButtonElement>("button", { name: "Create OBS link" });
  expect(create.disabled).toBe(false);
  fireEvent.click(video);
  await view.element.updateComplete;
  expect(create.disabled).toBe(true);
  fireEvent.click(view.screen.getByRole("button", { name: "Reset" }));
  await view.element.updateComplete;
  expect(create.disabled).toBe(false);
  expect(video.checked).toBe(false);
});

test("the issued URL preserves the output controls without starting the camera preview", async () => {
  const view = mount({
    [fleetRoute]: () => Response.json([{ ...printer, camera: { kind: "rtsp", shown: "Fixture" } }]),
    [`POST ${path}`]: created,
  });
  const fps = await view.screen.findByRole("combobox", { name: "Frame rate" });
  fireEvent.change(fps, { target: { value: "0" } });
  fireEvent.change(view.screen.getByRole("combobox", { name: "Text size" }), { target: { value: "large" } });
  fireEvent.click(view.screen.getByRole("button", { name: "Minimal" }));
  fireEvent.click(view.screen.getByRole("checkbox", { name: "Show Prism3D logo" }));
  fireEvent.input(view.screen.getByRole("slider"), { target: { value: "20" } });
  fireEvent.input(view.screen.getByLabelText("Gradient start"), { target: { value: "#123456" } });
  fireEvent.input(view.screen.getByLabelText("Gradient end"), { target: { value: "#abcdef" } });

  const { form } = await draftLink(view, "Original");
  fireEvent.submit(form);
  const url = new URL((await view.screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" })).value);
  expect(Object.fromEntries(url.searchParams)).toMatchObject({
    fps: "0",
    size: "large",
    style: "minimal",
    opacity: "20",
    from: "#123456",
    to: "#abcdef",
    logo: "0",
    video: "1",
  });
  expect(view.screen.queryByRole("img", { name: "Live camera" })).toBeNull();
});

test("the preview shows a paused job's estimated remaining time and active tool temperature", async () => {
  const view = previewFixture([
    {
      ...printer,
      job_state: "paused",
      job_progress: 0.5,
      print_duration: 3900,
      details: { ...noDetails, layer: 5, total_layers: 20 },
      toolheads: [
        { label: "T0", active: false, temperature: 190, target: 200 },
        { label: "T1", active: true, temperature: 224.5, target: 225 },
      ],
      nozzle_temp: 199,
    },
  ]);
  expect((await view.screen.findByRole("progressbar", { name: "Job progress" })).getAttribute("aria-valuenow")).toBe(
    "50",
  );
  expect(view.screen.getByTitle("Paused").textContent).toBe("Paused");
  expect(view.screen.getByText("1 h 5 min left").textContent).toBe("1 h 5 min left");
  expect(view.screen.getByText("Layer 5 of 20").textContent).toBe("Layer 5 of 20");
  expect(view.screen.getByText("Nozzle 225°C").textContent).toBe("Nozzle 225°C");
});

test("switching between preparing, offline and idle printers does not show stale job progress", async () => {
  const view = previewFixture([
    { ...printer, details: { ...noDetails, preparing: "Heating" } },
    { ...printer, id: "two", name: "Bench Two", status: "unavailable" },
    { ...printer, id: "three", name: "Bench Three", job_state: "complete", plate_cleared: true },
  ]);
  const select = await view.screen.findByRole("combobox", { name: "Printer" });
  expect(view.screen.getByTitle("Preparing").textContent).toBe("Preparing");
  expect(view.screen.queryByRole("progressbar")).toBeNull();
  fireEvent.change(select, { target: { value: "two" } });
  expect((await view.screen.findByTitle("Offline")).textContent).toBe("Offline");
  expect(view.screen.queryByRole("progressbar")).toBeNull();
  fireEvent.change(select, { target: { value: "three" } });
  expect((await view.screen.findByTitle("Idle")).textContent).toBe("Idle");
  expect(view.screen.queryByRole("progressbar")).toBeNull();
});
