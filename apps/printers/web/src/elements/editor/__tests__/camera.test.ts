import { expect, test } from "bun:test";
import { fireEvent, waitFor } from "@testing-library/dom";
import type { Printer } from "../../../fleet-data/printers";
import { bambu, click, deferred, enter, local, mount, type View } from "./fixture";

const testCamera = "POST /api/printers/camera/test";
const image = (kind = "mjpeg") => Response.json({ kind, width: 1280, height: 720, bytes: 4900, elapsed_ms: 201 });

async function outcome(view: View, code: string) {
  await waitFor(() =>
    expect(view.screen.getAllByRole("status").map((node) => node.dataset["outcome"])).toContain(code),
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
  expect(view.screen.getAllByRole("status").map((node) => node.dataset["outcome"])).not.toContain("received");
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
    expect(view.screen.getAllByRole("status").map((node) => node.dataset["outcome"])).not.toContain("received"),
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
