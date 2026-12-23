import { expect, test } from "bun:test";
import { fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import { fieldLabels, type OverlayField } from "../../../overlays/options";
import { printer } from "../../../workshop/__tests__/fixtures";
import { copyUrl } from "../link";
import { StreamingOverlays } from "../streaming-overlays";

const overlayRevision = ["connection", "camera", "still", "discovery"];
const source = printer({
  camera: { kind: "mjpeg", shown: "Camera" },
  overlay_revision: overlayRevision,
});
const defaultFields: OverlayField[] = ["name", "status", "progress", "layers", "left", "nozzle", "bed"];
const defaultScope = "Printer name · Status · Progress bar · Layers · Time left · Nozzle · Bed";
const path = "/api/printers/overlay-tokens";
const button = (name: string) => screen.getByRole("button", { name });
const tab = (name: string) => screen.getByRole("tab", { name });
const choice = (name: string) => screen.getByRole("combobox", { name });
const check = (name: string) => screen.getByRole<HTMLInputElement>("checkbox", { name });
const review = () => within(screen.getByRole("dialog", { name: "Create OBS link" }));

test("if the clipboard is denied, the URL is selected for manual copy", async () => {
  const input = document.createElement("input");
  input.value = "example";
  const outcome = await copyUrl(input, { writeText: () => Promise.reject(new Error("denied")) });
  expect(outcome).toBe("manual");
  expect(input.selectionStart).toBe(0);
  expect(input.selectionEnd).toBe(input.value.length);
});

test("the builder handles a missing fleet and retries without blocking token management", async () => {
  const user = userEvent.setup();
  const api = fakeApi({ "GET /api/printers": { status: 500 }, [`GET ${path}`]: { body: { tokens: [] } } });
  render(<StreamingOverlays />);
  expect(screen.getByRole("heading", { name: "Streaming overlays" })).toBeTruthy();
  expect(screen.getByRole("link", { name: "Printers" }).getAttribute("href")).toBe("/settings?category=printers");
  await screen.findByRole("alert");
  api.route("GET /api/printers", { body: [] });
  await user.click(button("Try again"));
  expect(await screen.findByText(/Add a printer/)).toBeTruthy();
  await user.click(tab("Overlay tokens"));
  expect(await screen.findByText("No overlay tokens yet.")).toBeTruthy();
  await user.click(button("New overlay"));
  expect(tab("Overlay builder").getAttribute("aria-selected")).toBe("true");
});

test("preview opts in per camera, enlarges the output and stops on a source or video change", async () => {
  const user = userEvent.setup();
  const other = printer({ ...source, id: "2", name: "Two" });
  fakeApi({ "GET /api/printers": { body: [source, other] } });
  render(<StreamingOverlays />);
  await user.click(await screen.findByRole("button", { name: "Show preview" }));
  await user.click(button("View output"));
  expect(screen.getByRole("dialog", { name: "View output" })).toBeTruthy();
  await user.click(button("Close"));
  await user.click(button("Hide preview"));
  await user.click(button("Show preview"));
  await user.selectOptions(choice("Printer"), "2");
  await user.click(button("Show preview"));
  await user.click(check("Include camera video"));
  expect(screen.queryByRole("button", { name: "Hide preview" })).toBeNull();
  await user.click(check("Include camera video"));
  expect(button("Show preview")).toBeTruthy();
});

test("no shared camera: preview and creation cannot include private video or an empty scope", async () => {
  const user = userEvent.setup();
  const camera = {
    ...source.camera,
    kind: "rtsp" as const,
    shown: "Private",
    buddy: { printerId: "1", cameraId: "2" },
  };
  const api = fakeApi({
    "GET /api/printers": { body: [printer({ camera, overlay_revision: overlayRevision })] },
    [`POST ${path}`]: { status: 201, body: { id: "one", token: "sample" } },
  });
  render(<StreamingOverlays />);
  await screen.findByRole("heading", { name: "Source" });
  expect(check("Include camera video").checked).toBe(false);
  expect(check("Include camera video").disabled).toBe(true);
  expect(screen.queryByRole("button", { name: "Show preview" })).toBeNull();
  for (const field of defaultFields) await user.click(check(fieldLabels[field]));
  expect(button("Create OBS link")).toHaveProperty("disabled", true);
  await user.click(button("Reset"));
  await user.click(button("Create OBS link"));
  expect(review().getByText("Anyone with the link can see")).toBeTruthy();
  expect(review().getByText(`${defaultScope}. No controls or other printers.`)).toBeTruthy();
  await user.type(review().getByRole("textbox", { name: "Label" }), "Status");
  await user.click(review().getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(api.sent("POST", path)).toEqual([]);
  await user.click(button("Create OBS link"));
  await user.type(review().getByRole("textbox", { name: "Label" }), "Status");
  await user.click(review().getByRole("button", { name: "Create link" }));
  const link = await screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" });
  expect(new URL(link.value).searchParams.get("video")).toBe("0");
  expect(nth(api.sent("POST", path), 0).body).toEqual({
    printer_id: "1",
    revision: overlayRevision,
    label: "Status",
    fields: defaultFields,
    video: false,
    lifetime_hours: 24,
  });
});

test("confirming scope creates a single-use display of the configured OBS URL", async () => {
  const user = userEvent.setup();
  const api = fakeApi({
    "GET /api/printers": { body: [source] },
    [`POST ${path}`]: { status: 201, body: { id: "one", token: "sample" } },
  });
  render(<StreamingOverlays />);
  await user.click(await screen.findByRole("button", { name: "Portrait" }));
  await user.selectOptions(choice("Frame rate"), "10");
  await user.selectOptions(choice("Text size"), "large");
  await user.click(button("Ribbon"));
  await user.click(check("Show Prism3D logo"));
  await user.click(check(fieldLabels.file));
  fireEvent.change(screen.getByRole("slider", { name: "Backdrop opacity" }), { target: { value: "45" } });
  fireEvent.change(screen.getByLabelText("Gradient start"), { target: { value: "#112233" } });
  fireEvent.change(screen.getByLabelText("Gradient end"), { target: { value: "#445566" } });
  await user.click(button("Create OBS link"));
  const dialog = review();
  expect(dialog.getByText("U1 · 1080 × 1920 · 10 fps")).toBeTruthy();
  expect(dialog.getByText(`Camera video · ${defaultScope} · File name. No controls or other printers.`)).toBeTruthy();
  const create = dialog.getByRole("button", { name: "Create link" });
  expect(create).toHaveProperty("disabled", true);
  await user.type(dialog.getByRole("textbox", { name: "Label" }), " Studio ");
  await user.selectOptions(dialog.getByRole("combobox", { name: "Expires after" }), "720");
  expect(api.sent("POST", path)).toEqual([]);
  await user.click(create);
  const link = await screen.findByRole<HTMLInputElement>("textbox", { name: "OBS URL" });
  const fields: OverlayField[] = [...defaultFields, "file"];
  expect(nth(api.sent("POST", path), 0).body).toEqual({
    printer_id: "1",
    revision: overlayRevision,
    label: "Studio",
    fields,
    video: true,
    lifetime_hours: 720,
  });
  const url = new URL(link.value);
  expect(url.origin).toBe(window.location.origin);
  expect(url.pathname).toBe("/overlay");
  expect(url.hash).toBe("#sample");
  expect(Object.fromEntries(url.searchParams)).toEqual({
    layout: "portrait",
    style: "ribbon",
    size: "large",
    fps: "10",
    opacity: "45",
    from: "#112233",
    to: "#445566",
    logo: "0",
    video: "1",
    fields: fields.join(","),
  });
  expect(screen.getByRole("link", { name: "Open overlay" }).getAttribute("href")).toBe(link.value);
  await user.click(button("Copy URL"));
  expect(await navigator.clipboard.readText()).toBe(link.value);
  await user.click(button("Done"));
  expect(screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
  expect(screen.queryByRole("link", { name: "Open overlay" })).toBeNull();
});

test("a stale preview requires another confirmation and editing the scope removes the old URL", async () => {
  const user = userEvent.setup();
  const api = fakeApi({ "GET /api/printers": { body: [source] }, [`POST ${path}`]: { status: 409 } });
  render(<StreamingOverlays />);
  async function submit() {
    await user.click(await screen.findByRole("button", { name: "Create OBS link" }));
    await user.type(screen.getByRole("textbox", { name: "Label" }), "Studio");
    await user.click(button("Create link"));
  }
  await submit();
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("printer_changed");
  expect(button("Create link").hasAttribute("disabled")).toBe(true);
  await user.click(button("Cancel"));
  api.route(`POST ${path}`, { status: 201, body: { id: "one", token: "sample" } });
  await submit();
  await screen.findByRole("textbox", { name: "OBS URL" });
  await user.click(check("Include camera video"));
  expect(screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
});

test("a lost create response offers recovery, and leaving the builder discards a new link", async () => {
  const user = userEvent.setup();
  const api = fakeApi({
    "GET /api/printers": { body: [source] },
    [`POST ${path}`]: { status: 201, body: {} },
    [`GET ${path}`]: { body: { tokens: [] } },
  });
  render(<StreamingOverlays />);
  await user.click(await screen.findByRole("button", { name: "Create OBS link" }));
  await user.type(screen.getByRole("textbox", { name: "Label" }), "Studio");
  await user.click(button("Create link"));
  expect((await screen.findByRole("alert")).getAttribute("data-error")).toBe("unconfirmed");
  api.route(`POST ${path}`, { status: 201, body: { id: "one", token: "sample" } });
  await user.click(button("Create link"));
  await screen.findByRole("textbox", { name: "OBS URL" });
  await user.click(tab("Overlay tokens"));
  await user.keyboard("{ArrowLeft}");
  expect(tab("Overlay builder").getAttribute("aria-selected")).toBe("true");
  expect(screen.queryByRole("textbox", { name: "OBS URL" })).toBeNull();
});
