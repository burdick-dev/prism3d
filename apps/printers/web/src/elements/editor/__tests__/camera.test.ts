import { afterEach, expect, spyOn, test } from "bun:test";
import { fireEvent, waitFor, within } from "@testing-library/dom";
import type { Printer } from "../../../fleet-data/printers";
import {
  bambu,
  cleanEditorFixtures,
  click,
  closed,
  deferred,
  enter,
  error,
  local,
  mount,
  prusa,
  status,
  submit,
  type View,
} from "./fixture";

afterEach(cleanEditorFixtures);

const testCamera = "POST /api/printers/camera/test";
const image = (kind = "mjpeg") => Response.json({ kind, width: 1280, height: 720, bytes: 4900, elapsed_ms: 201 });

async function outcome(view: View, code: string) {
  await waitFor(() =>
    expect(view.screen.getAllByRole("status").some((node) => node.dataset["outcome"] === code)).toBe(true),
  );
}

test("custom camera format and still check send only the active address, never printer credentials", async () => {
  const view = mount({ routes: { [testCamera]: () => image() } });
  await click(view, "Custom URL", "radio");
  enter(view, "Address", "printer.invalid");
  enter(view, "API key (optional)", "invented-only-for-test");
  enter(view, "Camera URL", "https://camera.invalid/stream");
  await view.control.updateComplete;
  const format = view.screen.getByRole("combobox", { name: "Camera format" });
  fireEvent.change(format, { target: { value: "mjpeg" } });
  enter(view, "Snapshot URL (optional)", "https://camera.invalid/still");
  await click(view, "Test camera");
  await outcome(view, "received");
  await click(view, "Test snapshot");
  await outcome(view, "received");
  await waitFor(() =>
    expect(view.sent(testCamera)).toEqual([
      { source: "url", camera_kind: "mjpeg", camera: "https://camera.invalid/stream" },
      { source: "url", camera_kind: "snapshot", camera: "https://camera.invalid/still" },
    ]),
  );
});

test("a saved URL remains private when checking its changed format or a new snapshot", async () => {
  const printer: Printer = {
    ...local,
    camera: { kind: "mjpeg", shown: "https://camera.invalid", revision: "stream" },
    camera_config: { custom: true, kind: "auto", snapshot: "https://still.invalid" },
  };
  const view = mount({
    mode: "edit",
    printer: local.id,
    routes: {
      "GET /api/printers/": () => Response.json([printer]),
      [testCamera]: () => image(),
    },
  });
  const format = await view.screen.findByRole("combobox", { name: "Camera format" });
  fireEvent.change(format, { target: { value: "mjpeg" } });
  await click(view, "Test camera");
  await outcome(view, "received");
  enter(view, "Snapshot URL (optional)", "https://new-still.invalid/photo.jpg");
  await click(view, "Test snapshot");
  await waitFor(() =>
    expect(view.sent(testCamera)).toEqual([
      { source: "saved", printer_id: local.id, camera_kind: "mjpeg" },
      { source: "url", camera_kind: "snapshot", camera: "https://new-still.invalid/photo.jpg" },
    ]),
  );
});

test("a camera refusal is safe text and clears on any draft URL edit before retry", async () => {
  const view = mount({
    routes: {
      [testCamera]: () => Response.json({ error: "page", message: "fixture-secret-url" }, { status: 502 }),
    },
  });
  await click(view, "Custom URL", "radio");
  enter(view, "Camera URL", "https://camera.invalid/not-a-feed");
  await click(view, "Test camera");
  await outcome(view, "page");
  expect(view.screen.queryByText("fixture-secret-url", { exact: false })).toBeNull();
  enter(view, "Camera URL", "https://camera.invalid/feed");
  await view.control.updateComplete;
  expect(view.screen.getByRole("status").dataset["outcome"]).toBeUndefined();
  view.route(testCamera, () => image());
  await click(view, "Test camera");
  await outcome(view, "received");
  expect(view.sent("POST /api/printers/")).toEqual([]);
});

test("same-scheme edits and disconnection abort unfinished camera requests", async () => {
  const pending = deferred<Response>();
  const signals: AbortSignal[] = [];
  const view = mount({
    routes: {
      [testCamera]: ({ signal }) => {
        if (signal) signals.push(signal);
        return pending.promise;
      },
    },
  });
  await click(view, "Custom URL", "radio");
  enter(view, "Camera URL", "https://one.invalid");
  await click(view, "Test camera");
  await waitFor(() => expect(signals[0]?.aborted).toBe(false));
  enter(view, "Camera URL", "https://two.invalid");
  expect(signals[0]?.aborted).toBe(true);
  await click(view, "Test camera");
  await waitFor(() => expect(signals[1]?.aborted).toBe(false));
  view.control.remove();
  expect(signals[1]?.aborted).toBe(true);
  pending.resolve(image());
  expect(view.closed).toEqual([]);
});

test("only a selected USB device can be tested and changing it resets the result", async () => {
  const view = mount({
    routes: {
      "GET /api/printers/usb-cameras": () =>
        Response.json({
          devices: [
            { id: "camera-one", name: "Desk" },
            { id: "camera-two", name: "Bench" },
          ],
        }),
      [testCamera]: () => image("usb"),
    },
  });
  await click(view, "USB camera", "radio");
  await view.screen.findByRole("option", { name: "Desk" });
  const selector = view.screen.getByRole("combobox", { name: "USB device" });
  expect(view.screen.queryByRole("button", { name: "Test camera" })).toBeNull();
  fireEvent.change(selector, { target: { value: "camera-one" } });
  await click(view, "Test camera");
  await outcome(view, "received");
  expect(view.sent(testCamera)).toEqual([{ source: "usb", usb_id: "camera-one" }]);
  fireEvent.change(selector, { target: { value: "camera-two" } });
  await view.control.updateComplete;
  expect(view.screen.getAllByRole("status").some((node) => node.dataset["outcome"] === "received")).toBe(false);
});

const discovered: NonNullable<Printer["camera_choices"]> = {
  source: "automatic",
  automatic: "front",
  revision: "first",
  cameras: [{ uid: "front", name: "Front", enabled: true, service: "mjpeg", kind: "mjpeg" }],
};

test("Moonraker sends no UID for Automatic and discards a tested choice on discovery revision", async () => {
  const printer = { ...local, camera_choices: discovered };
  const view = mount({
    mode: "edit",
    printer: local.id,
    routes: {
      "GET /api/printers/": () => Response.json([printer]),
      [testCamera]: () => image(),
    },
  });
  await click(view, "Test camera");
  await outcome(view, "received");
  await click(view, "A specific camera", "radio");
  await click(view, "Test camera");
  await outcome(view, "received");
  expect(view.sent(testCamera)).toEqual([
    { source: "discovered", printer_id: local.id },
    { source: "discovered", printer_id: local.id, uid: "front" },
  ]);
  view.update({ ...printer, camera_choices: { ...discovered, revision: "second" } });
  await waitFor(() =>
    expect(view.screen.getAllByRole("status").some((node) => node.dataset["outcome"] === "received")).toBe(false),
  );
});

test("forgetting a custom Bambu camera tests the saved built-in connection and Keep restores the camera", async () => {
  const printer: Printer = {
    ...local,
    model: bambu,
    serial: "fixture-serial",
    camera: { kind: "mjpeg", shown: "https://camera.invalid" },
    camera_config: { custom: true, kind: "auto" },
  };
  const view = mount({
    mode: "edit",
    printer: local.id,
    routes: {
      "GET /api/printers/": () => Response.json([printer]),
      [testCamera]: () => Response.json({ error: "liveview", port: 6000 }, { status: 502 }),
    },
  });
  await view.screen.findByRole("heading", { name: "Edit printer" });
  enter(view, "Address", "unrelated-draft.invalid");
  await click(view, "Forget the saved camera");
  await click(view, "Test camera");
  await outcome(view, "liveview");
  expect(view.sent(testCamera)).toEqual([{ source: "builtin", printer_id: local.id }]);
  view.route(testCamera, () => Response.json({ error: "no_frame", port: 6000 }, { status: 502 }));
  await click(view, "Test camera");
  await outcome(view, "no_frame");
  await click(view, "Keep it");
  expect(view.screen.getByLabelText("Camera URL (optional)")).toBeInstanceOf(HTMLInputElement);
});

test.each([
  ["no_frame", "no_frame"],
  ["certificate", "certificate"],
  ["unsupported", "unsupported"],
  ["unreachable", "unreachable"],
  ["unrecognized", "retry"],
] as const)("a camera report %s uses the recognized result %s", async (reason, expected) => {
  const view = mount({ routes: { [testCamera]: () => Response.json({ error: reason }, { status: 502 }) } });
  await click(view, "Custom URL", "radio");
  enter(view, "Camera URL", "https://camera.invalid/feed");
  await click(view, "Test camera");
  await outcome(view, expected);
});

test("a refused camera session returns to the existing sign-in path without saving", async () => {
  const view = mount({ routes: { [testCamera]: () => status(401) } });
  using navigate = spyOn(view.win.location, "assign").mockImplementation(() => {});
  await click(view, "Custom URL", "radio");
  enter(view, "Camera URL", "https://camera.invalid/feed");
  await click(view, "Test camera");
  await outcome(view, "signed_out");
  expect(navigate).toHaveBeenCalledWith("/login?next=%2F");
  expect(view.sent("POST /api/printers/")).toEqual([]);
});

const edit = `POST /api/printers/${local.id}`;

function editCamera(
  printer: Printer,
  routes: Record<string, (init: RequestInit) => Response | Promise<Response>> = {},
) {
  return {
    mode: "edit" as const,
    printer: printer.id,
    routes: { "GET /api/printers/": () => Response.json([printer]), ...routes },
  };
}

test("a missing saved USB device stays selected; a failed refresh can recover without substituting another device", async () => {
  const printer: Printer = {
    ...local,
    model: bambu,
    serial: "fixture-serial",
    camera: { kind: "usb", shown: "USB camera" },
    camera_config: { custom: false, kind: "auto", usb_id: "saved" },
  };
  const view = mount(
    editCamera(printer, {
      "GET /api/printers/usb-cameras": () => status(503),
      [testCamera]: () => Response.json({ error: "unreachable" }, { status: 502 }),
    }),
  );
  await error(view, "usb_devices");
  expect(view.screen.getByRole("combobox", { name: "USB device" })).toHaveProperty("value", "saved");
  view.route("GET /api/printers/usb-cameras", () => Response.json({ devices: [{ id: "new", name: "Bench" }] }));
  await click(view, "Refresh");
  await view.screen.findByRole("option", { name: "Bench" });
  const selector = view.screen.getByRole("combobox", { name: "USB device" });
  expect(selector).toHaveProperty("value", "saved");
  expect(view.screen.queryByRole("button", { name: "Test camera" })).toBeNull();
  fireEvent.change(selector, { target: { value: "new" } });
  await click(view, "Test camera");
  await outcome(view, "unreachable");
  view.route("GET /api/printers/usb-cameras", () => Response.json({ devices: [] }));
  await click(view, "Refresh");
  await waitFor(() => expect(selector).toHaveProperty("value", ""));
  expect(view.screen.queryByRole("button", { name: "Test camera" })).toBeNull();
});

test("USB inventory starts only on selection and a refresh still requires explicitly choosing a device", async () => {
  const inventory = "GET /api/printers/usb-cameras";
  const create = "POST /api/printers/";
  const front = { id: "fixture-front", name: "Front USB" };
  const initial = deferred<Response>();
  const view = mount({
    routes: {
      [inventory]: (init) => (init.cache === "no-store" ? initial.promise : Response.json({ devices: [front] })),
      [create]: () => status(201),
    },
  });
  await view.screen.findByRole("radio", { name: "Automatic" });
  expect(view.screen.queryByRole("combobox", { name: "USB device" })).toBeNull();
  expect(view.requests(inventory)).toEqual([]);
  await click(view, "USB camera", "radio");
  const refresh = view.screen.getByRole("button", { name: "Refresh" });
  expect(refresh).toHaveProperty("disabled", true);
  initial.resolve(Response.json({ devices: [] }));
  await waitFor(() => expect(refresh).toHaveProperty("disabled", false), { container: view.control });
  const device = view.screen.getByRole<HTMLSelectElement>("combobox", { name: "USB device" });
  const choices = within(device);
  const values = () => choices.getAllByRole<HTMLOptionElement>("option").map((option) => option.value);
  expect(values()).toEqual([""]);
  expect(choices.getByRole<HTMLOptionElement>("option", { name: "Choose a camera" }).disabled).toBe(true);
  // Host enumeration and the save payload do not disclose who can see the USB images.
  expect(view.screen.getByText(/images from USB cameras.*finish photos/i)).toBeInstanceOf(HTMLParagraphElement);
  view.route(inventory, () => Response.json({ devices: [front] }));
  await click(view, "Refresh");
  expect((await choices.findByRole<HTMLOptionElement>("option", { name: front.name })).value).toBe(front.id);
  expect(values()).toEqual(["", front.id]);
  expect(device.value).toBe("");
  expect(device.required).toBe(true);
  enter(view, "Printer name", "Fixture");
  enter(view, "Address", "printer.invalid");
  await submit(view, "Connect");
  expect(view.sent(create)).toEqual([]);
  expect(view.screen.queryByRole("button", { name: "Test camera" })).toBeNull();
  fireEvent.change(device, { target: { value: front.id } });
  await view.control.updateComplete;
  enter(view, "Snapshot URL (optional)", "https://camera.invalid/photo");
  expect(view.screen.queryByRole("button", { name: "Show preview" })).toBeNull();
  await submit(view, "Connect");
  await closed(view);
  expect(view.sent(create)).toEqual([
    expect.objectContaining({
      camera_source: "usb:fixture-front",
      snapshot_url: "https://camera.invalid/photo",
    }),
  ]);
});

test("a missing saved discovered camera is kept while unavailable discovery rows cannot be picked", async () => {
  const printer: Printer = {
    ...local,
    camera_choices: {
      source: "uid:retired",
      revision: "new",
      automatic: null,
      cameras: [
        { uid: "still", name: "Only stills", service: "snapshot", kind: null, enabled: true },
        { uid: "disabled", name: "Off by printer", service: "mjpeg", kind: null, enabled: false },
      ],
    },
  };
  const view = mount(editCamera(printer, { [edit]: () => status(204) }));
  expect(await view.screen.findByRole("radio", { name: "Only stills" })).toHaveProperty("disabled", true);
  expect(view.screen.getByRole("radio", { name: "Off by printer" })).toHaveProperty("disabled", true);
  expect(view.screen.getByRole("radio", { name: "A specific camera" })).toHaveProperty("checked", true);
  expect(view.screen.queryByRole("button", { name: "Test camera" })).toBeNull();
  await submit(view, "Save changes");
  await closed(view);
  const [draft] = view.sent(edit);
  expect(draft).not.toHaveProperty("camera_source");
});

test("switching a local USB source to the built-in camera forgets the old binding", async () => {
  const printer: Printer = {
    ...local,
    model: bambu,
    serial: "fixture-serial",
    camera_rotation: 90,
    camera_config: { usb_id: "saved", kind: "auto", custom: false, snapshot: "https://still.invalid" },
  };
  const view = mount(editCamera(printer, { [edit]: () => status(204) }));
  await click(view, "Built-in camera or URL", "radio");
  const rotation = view.screen.getByRole("combobox", { name: "Camera rotation" });
  fireEvent.change(rotation, { target: { value: "" } });
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(edit)).toEqual([expect.objectContaining({ forget_camera: true, camera_rotation: null })]);
});

test("explicitly forgetting the saved still is reversible until save", async () => {
  const printer: Printer = {
    ...local,
    camera: { kind: "mjpeg", shown: "https://camera.invalid" },
    camera_config: { custom: true, kind: "mjpeg", snapshot: "https://still.invalid" },
  };
  const view = mount(editCamera(printer, { [edit]: () => status(204) }));
  await click(view, "Forget the saved snapshot URL");
  expect(view.screen.queryByLabelText("Snapshot URL (optional)")).toBeNull();
  await click(view, "Keep it");
  expect(view.screen.getByLabelText("Snapshot URL (optional)")).toBeInstanceOf(HTMLInputElement);
  await click(view, "Forget the saved snapshot URL");
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(edit)).toEqual([expect.objectContaining({ forget_snapshot_url: true })]);
});

test("disabling a saved source hides rotation and preview immediately", async () => {
  const printer: Printer = {
    ...local,
    camera: { kind: "mjpeg", shown: "https://camera.invalid" },
    camera_config: { custom: true, kind: "mjpeg", snapshot: "https://still.invalid" },
  };
  const view = mount(editCamera(printer));
  await click(view, "Disabled", "radio");
  expect(view.screen.queryByRole("combobox", { name: "Camera rotation" })).toBeNull();
  expect(view.screen.queryByRole("button", { name: "Show preview" })).toBeNull();
});

test("saved-camera preview asks the publication loader only on demand and passes the current rotation", async () => {
  const camera = { kind: "mjpeg", shown: "https://camera.invalid" } as const;
  const pending = deferred<HTMLElement>();
  const requests: string[][] = [];
  const view = mount({
    ...editCamera({ ...local, camera, camera_config: { kind: "auto", custom: false } }),
    // Observe the publication boundary, not the camera renderer or its media transport.
    placeElement: (owner, tag) => {
      requests.push([owner, tag]);
      return pending.promise;
    },
  });
  await view.screen.findByRole("button", { name: "Show preview" });
  expect(requests).toEqual([]);
  const rotation = view.screen.getByRole("combobox", { name: "Camera rotation" });
  fireEvent.change(rotation, { target: { value: "270" } });
  await click(view, "Show preview");
  expect(requests).toEqual([["printers", "printers-camera"]]);
  const publication = view.doc.createElement("printers-camera");
  pending.resolve(publication);
  await waitFor(() => expect(publication.isConnected).toBe(true));
  expect(publication.getAttribute("presentation")).toBe("preview");
  expect(publication.getAttribute("printer-id")).toBe(local.id);
  expect(publication).toHaveProperty(
    "camera",
    expect.objectContaining({ orientation: expect.objectContaining({ rotation: 270 }) }),
  );
  await click(view, "Hide preview");
  expect(publication.isConnected).toBe(false);
});

test("an unavailable camera publication fails within the form without disabling editing", async () => {
  const printer: Printer = { ...local, camera: { kind: "mjpeg", shown: "https://camera.invalid" } };
  const view = mount(editCamera(printer, { [edit]: () => status(204) }));
  await click(view, "Show preview");
  await error(view, "camera_preview");
  await submit(view, "Save changes");
  await closed(view);
});

test("PrusaLink discloses that Buddy3D is shared and saves the camera separately from the printer address", async () => {
  const address = "printer.invalid";
  const camera = "rtsp://camera.invalid/live";
  const view = mount(editCamera({ ...local, model: prusa, address, camera: null }, { [edit]: () => status(204) }));
  const group = within(await view.screen.findByRole("group", { name: "Camera" }));
  // The saved addresses alone do not disclose the feed's workshop visibility.
  expect(group.getByText(/This feed is shared with the workshop/)).toBeInstanceOf(HTMLParagraphElement);
  expect(group.getByRole("radio", { name: "Camera URL" })).toHaveProperty("checked", true);
  expect(group.getByRole("textbox", { name: "Camera URL (optional)" })).toHaveProperty("value", "");
  enter(view, "Camera URL (optional)", camera);
  await submit(view, "Save changes");
  await closed(view);
  const [request] = view.sent(edit);
  expect(request).toEqual(expect.objectContaining({ address, camera }));
  expect(request).not.toHaveProperty("camera_source");
});

test("an explicitly selected HTTP JPEG feed hides the redundant still and discloses finish photos", async () => {
  const camera = "https://camera.invalid/view";
  const create = "POST /api/printers/";
  const view = mount({ routes: { [create]: () => status(201) } });
  await click(view, "Custom URL", "radio");
  enter(view, "Printer name", "Fixture");
  enter(view, "Address", "printer.invalid");
  enter(view, "Camera URL", camera);
  await view.control.updateComplete;
  const format = view.screen.getByRole("combobox", { name: "Camera format" });
  fireEvent.change(format, { target: { value: "snapshot" } });
  await view.control.updateComplete;
  expect(view.screen.getByRole("option", { name: "JPEG snapshots" })).toHaveProperty("selected", true);
  expect(view.screen.queryByRole("textbox", { name: "Snapshot URL (optional)" })).toBeNull();
  expect(view.screen.getByText(/may be shared as finish photos/)).toBeInstanceOf(HTMLParagraphElement);
  await submit(view, "Connect");
  await closed(view);
  const [request] = view.sent(create);
  expect(request).toEqual(expect.objectContaining({ camera, camera_kind: "snapshot" }));
  expect(request).not.toHaveProperty("snapshot_url");
});

test("replacing a saved camera starts with Auto and the default still placeholder, but clearing restores the saved ones", async () => {
  const snapshot = "https://saved.invalid";
  const printer: Printer = {
    ...local,
    camera: { kind: "mjpeg", shown: "https://camera.invalid" },
    camera_config: { custom: true, kind: "mjpeg", snapshot },
  };
  const view = mount(editCamera(printer));
  await view.screen.findByRole("combobox", { name: "Camera format" });
  enter(view, "Camera URL (optional)", "http://other.invalid/view");
  await view.control.updateComplete;
  expect(view.screen.getByRole("combobox", { name: "Camera format" })).toHaveProperty("value", "auto");
  expect(view.screen.getByRole("textbox", { name: "Snapshot URL (optional)" })).toHaveProperty(
    "placeholder",
    "https://camera.local/snapshot.jpg",
  );
  enter(view, "Camera URL (optional)", "");
  await view.control.updateComplete;
  expect(view.screen.getByRole("combobox", { name: "Camera format" })).toHaveProperty("value", "mjpeg");
  expect(view.screen.getByRole("textbox", { name: "Snapshot URL (optional)" })).toHaveProperty("placeholder", snapshot);
});

test("a standalone still is not also a custom live URL", async () => {
  const snapshot = "https://saved.invalid";
  const printer: Printer = {
    ...local,
    model: prusa,
    camera: { kind: "snapshot", shown: snapshot },
    camera_config: { custom: false, kind: "auto", snapshot },
  };
  const view = mount(editCamera(printer));
  const camera = await view.screen.findByRole("textbox", { name: "Camera URL (optional)" });
  expect(view.screen.queryByRole("button", { name: "Forget the saved camera" })).toBeNull();
  expect(camera).toHaveProperty("placeholder", "rtsp://camera.local/live");
  expect(view.screen.getByRole("textbox", { name: "Snapshot URL (optional)" })).toHaveProperty("placeholder", snapshot);
});

test("pinning a discovered camera discards the automatic still draft and uses a new independent still", async () => {
  const printer: Printer = {
    ...local,
    camera_choices: discovered,
    camera_config: { custom: false, kind: "auto", snapshot: "https://saved.invalid" },
  };
  const view = mount(editCamera(printer, { [edit]: () => status(204) }));
  await view.screen.findByRole("textbox", { name: "Snapshot URL (optional)" });
  enter(view, "Snapshot URL (optional)", "https://discard.invalid/photo");
  await click(view, "A specific camera", "radio");
  const still = view.screen.getByRole("textbox", { name: "Snapshot URL (optional)" });
  expect(still).toHaveProperty("value", "");
  expect(still).toHaveProperty("placeholder", "https://camera.local/snapshot.jpg");
  expect(view.screen.getByText("Changing the camera clears the saved snapshot URL.")).toBeInstanceOf(
    HTMLParagraphElement,
  );
  enter(view, "Snapshot URL (optional)", "https://new.invalid/photo");
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(edit)).toEqual([
    expect.objectContaining({ camera_source: "uid:front", snapshot_url: "https://new.invalid/photo" }),
  ]);
});
