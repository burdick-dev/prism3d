import { expect, test } from "bun:test";
import { resolveObjectURL } from "node:buffer";
import { fireEvent, within } from "@testing-library/dom";
import { api, fixture, linked, member, printer, settle, status, target } from "./fixture";

const SAVE = { name: "Save changes" };
const CAMERA = { name: "Buddy3D camera IP (optional)" };
const TOGGLE = { name: "Prusa Connect snapshots" };
const camera = {
  kind: "rtsp" as const,
  shown: "rtsp://192.168.1.72/live",
  id: "537b2d29-2506-4600-9269-07a457de9be4",
};
const labels = { name: printer.name, location: printer.location };

test("private labels are trimmed and a blank location clears it while leaving the saved camera untouched", async () => {
  const host = fixture();
  const mounted = host.mount("edit", { ...printer, camera });
  const dialog = within(await mounted.screen.findByRole("dialog", { name: "Edit printer" }));
  const name = dialog.getByRole<HTMLInputElement>("textbox", { name: "Name" });
  const location = dialog.getByRole<HTMLInputElement>("textbox", { name: "Location" });
  expect(name.value).toBe(printer.name);
  expect(location.value).toBe("Loft");
  fireEvent.input(name, { target: { value: " " } });
  await mounted.view.updateComplete;
  expect(dialog.getByRole<HTMLButtonElement>("button", SAVE).disabled).toBe(true);
  fireEvent.input(name, { target: { value: " Orbit " } });
  fireEvent.input(location, { target: { value: "" } });
  await mounted.view.updateComplete;
  fireEvent.submit(dialog.getByRole("form"));
  await settle();
  expect(mounted.screen.queryByRole("dialog")).toBeNull();
  expect(host.calls.map(({ path, body }) => ({ path, body }))).toEqual([
    { path: `${api}/edit`, body: { ...target, name: "Orbit", location: null } },
  ]);
});

test("only the supported private address or standard Buddy3D URL can be saved", async () => {
  const host = fixture();
  const mounted = host.mount("edit", { ...printer, camera });
  await mounted.screen.findByRole("dialog");
  const input = mounted.screen.getByRole<HTMLInputElement>("textbox", CAMERA);
  expect(input.required).toBe(false);
  expect(input.placeholder).toBe("192.168.1.72");
  for (const address of [
    "203.0.113.12",
    "camera.example",
    "192.168.1.300",
    "rtsp://10.0.0.5:8554/live",
    "rtsp://fixture:example@10.0.0.5/live",
    "rtsp://10.0.0.5/other",
  ]) {
    fireEvent.input(input, { target: { value: address } });
    await mounted.view.updateComplete;
    expect(input.getAttribute("aria-invalid")).toBe("true");
    expect(mounted.screen.getByRole<HTMLButtonElement>("button", SAVE).disabled).toBe(true);
  }
  expect(host.calls).toEqual([]);
  fireEvent.input(input, { target: { value: "rtsp://172.16.0.8:554/live" } });
  await mounted.view.updateComplete;
  fireEvent.submit(mounted.screen.getByRole("form"));
  await settle();
  expect(host.calls[0]?.body).toEqual({ ...target, ...labels, buddy_camera: "172.16.0.8" });
});

test("forgetting a camera is reversible before save and sends null only when confirmed", async () => {
  const host = fixture();
  const mounted = host.mount("edit", { ...printer, camera });
  await mounted.click("Forget camera");
  expect(mounted.screen.queryByRole("textbox", CAMERA)).toBeNull();
  await mounted.click("Keep camera");
  await mounted.screen.findByRole("textbox", CAMERA);
  await mounted.click("Forget camera");
  expect(host.calls).toEqual([]);
  fireEvent.submit(mounted.screen.getByRole("form"));
  await settle();
  expect(host.calls[0]?.body).toEqual({ ...target, ...labels, buddy_camera: null });
});

test("a member can turn off snapshots without Buddy3D access and an open photo is revoked before a fleet reload", async () => {
  const source = { ...linked, can_manage_camera: false };
  const host = fixture(
    ({ path }) =>
      path === `${api}/snapshot`
        ? new Response(new Uint8Array([0xff, 0xd8, 0xff, 0xd9]), {
            headers: {
              "Content-Type": "image/jpeg",
              "X-Prusa-Captured-At": "2026-11-25T17:58:00Z",
              "X-Prusa-Age-Seconds": "5",
            },
          })
        : status(204),
    member,
  );
  const photo = host.mount("snapshot", source);
  await photo.click("View snapshot");
  const image = await photo.screen.findByRole<HTMLImageElement>("img", { name: "Prusa Connect snapshot" });
  const url = image.src;
  const manage = host.mount("edit", source);
  const dialog = within(await manage.screen.findByRole("dialog", { name: "Manage Prusa Connect" }));
  expect(dialog.queryByRole("textbox", CAMERA)).toBeNull();
  expect(dialog.queryByRole("button", { name: "Forget camera" })).toBeNull();
  const flag = dialog.getByRole<HTMLInputElement>("checkbox", TOGGLE);
  expect(flag.checked).toBe(true);
  fireEvent.click(flag);
  fireEvent.submit(dialog.getByRole("form"));
  await settle();
  expect(host.calls.at(-1)?.body).toEqual({ ...target, ...labels, cloud_snapshots: false });
  expect(resolveObjectURL(url)).toBeUndefined();
  expect(photo.screen.queryByRole("img")).toBeNull();
  expect(photo.screen.queryByRole("button")).toBeNull();
});

test("enabling snapshots is independent of a saved Buddy3D address; a restored checkbox omits the flag", async () => {
  const host = fixture();
  const mounted = host.mount("edit", { ...printer, camera, cloud_snapshots: false });
  const toggle = await mounted.screen.findByRole<HTMLInputElement>("checkbox", TOGGLE);
  expect(toggle.checked).toBe(false);
  fireEvent.click(toggle);
  fireEvent.submit(mounted.screen.getByRole("form"));
  await settle();
  expect(host.calls[0]?.body).toEqual({ ...target, ...labels, cloud_snapshots: true });
  const next = host.mount("edit", { ...printer, camera });
  const newToggle = await next.screen.findByRole<HTMLInputElement>("checkbox", TOGGLE);
  fireEvent.click(newToggle);
  fireEvent.click(newToggle);
  fireEvent.submit(next.screen.getByRole("form"));
  await settle();
  expect(host.calls[1]?.body).toEqual({ ...target, ...labels });
});

test("an edit refusal keeps the draft, but replacing the binding starts a new draft", async () => {
  const host = fixture(() => status(500));
  const mounted = host.mount("edit");
  const name = await mounted.screen.findByRole<HTMLInputElement>("textbox", { name: "Name" });
  fireEvent.input(name, { target: { value: " Orbit " } });
  fireEvent.submit(mounted.screen.getByRole("form"));
  expect((await mounted.screen.findByRole("alert")).getAttribute("data-error")).toBe("edit_failed");
  expect(name.value).toBe(" Orbit ");
  mounted.view.snapshot = { ...printer, name: "Another printer", revision: "new-revision" };
  await mounted.view.updateComplete;
  expect(mounted.screen.getByRole<HTMLInputElement>("textbox", { name: "Name" }).value).toBe("Another printer");
  expect(mounted.screen.queryByRole("alert")).toBeNull();
});

test("Add local connection closes the private dialog and requests the private binding editor", async () => {
  const host = fixture();
  const edit = host.mount("edit", { ...printer, can_add_local: true });
  const event = Promise.withResolvers<unknown>();
  host.doc.body.addEventListener(
    "printer-editor-open",
    (open) => {
      if (open instanceof CustomEvent) event.resolve(open.detail);
    },
    { once: true },
  );
  await edit.click("Add local connection");
  expect(await event.promise).toEqual({
    mode: "link",
    id: "prusa:e025628b-35c3-48f5-aaf4-e13c8f2c9f7e:52038799-aa3a-45ca-ad08-125850ea35a2:d3298caf-16ca-46af-9776-84d5e4e59dcd:",
  });
  await edit.view.updateComplete;
  expect(edit.screen.queryByRole("dialog")).toBeNull();
  expect(host.calls).toEqual([]);
});

test("unlinking requires a distinct, focused confirmation and only removes the personal binding", async () => {
  const host = fixture();
  const mounted = host.mount("edit", linked);
  await mounted.click("Unlink Prusa Connect");
  const confirmation = within(await mounted.screen.findByRole("alertdialog", { name: "Unlink Prusa Connect?" }));
  expect(host.doc.activeElement).toBe(confirmation.getByRole("button", { name: "Cancel" }));
  expect(host.calls).toEqual([]);
  fireEvent.click(confirmation.getByRole("button", { name: "Unlink Prusa Connect" }));
  await settle();
  expect(mounted.screen.queryByRole("alertdialog")).toBeNull();
  expect(host.calls.map(({ path, body }) => ({ path, body }))).toEqual([{ path: `${api}/remove`, body: target }]);
});

test("removal can be cancelled or retried after a refusal and never operates the shared printer", async () => {
  let code = 500;
  const host = fixture(() => status(code));
  const first = host.mount("remove");
  const modal = await first.screen.findByRole("alertdialog", { name: `Remove ${printer.name}?` });
  fireEvent(modal, new Event("cancel", { cancelable: true }));
  await first.view.updateComplete;
  expect(first.screen.queryByRole("alertdialog")).toBeNull();
  expect(host.calls).toEqual([]);
  const next = host.mount("remove");
  await next.click("Remove printer");
  expect((await next.screen.findByRole("alert")).getAttribute("data-error")).toBe("remove_failed");
  code = 204;
  await next.click("Remove printer");
  await settle();
  expect(next.screen.queryByRole("alertdialog")).toBeNull();
  expect(host.calls.at(-1)?.body).toEqual(target);
});
