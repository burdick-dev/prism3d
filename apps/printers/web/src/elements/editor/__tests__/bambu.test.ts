import { afterEach, expect, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import type { Printer } from "../../../fleet-data/printers";
import {
  bambu,
  choose,
  cleanEditorFixtures,
  click,
  closed,
  deferred,
  enter,
  error,
  local,
  mount,
  status,
  submit,
  type View,
} from "./fixture";

afterEach(cleanEditorFixtures);

const create = "POST /api/printers/";
const checkNew = "POST /api/printers/bambu-check";
const checkSaved = `POST /api/printers/${local.id}/bambu-check`;
const save = `POST /api/printers/${local.id}`;
const mode = (developer_mode: string) => Response.json({ developer_mode });
const checkedPrinter: Printer = {
  ...local,
  model: bambu,
  serial: "fixture-serial",
  connection_revision: "old-connection",
  developer_mode: "unverified",
  bambu_controls: "manual",
};

async function readyAdd(view: View) {
  await view.screen.findByRole("combobox", { name: "Model" });
  await choose(view, "Printer type", /Bambu Lab/);
  expect(view.screen.getByLabelText("Serial number")).toHaveProperty("required", true);
  expect(view.screen.getByLabelText("LAN access code")).toHaveProperty("required", true);
  enter(view, "Printer name", "Bench");
  enter(view, "Location (optional)", "Lab");
  enter(view, "Address", "bench.invalid");
  enter(view, "Serial number", "invented-serial");
  enter(view, "LAN access code", "invented-code");
  enter(view, "Camera URL (optional)", "rtsp://camera.invalid/private");
}

function readyEdit(
  routes: Record<string, (init: RequestInit) => Response | Promise<Response>>,
  printer = checkedPrinter,
) {
  return mount({
    mode: "edit",
    printer: local.id,
    routes: { "GET /api/printers/": () => Response.json([printer]), ...routes },
  });
}

async function manual(view: View, label: string) {
  await click(view, "I checked Developer Mode");
  const accept = await view.screen.findByRole("button", { name: label });
  expect(accept).toHaveProperty("disabled", true);
  await click(view, /I checked on the printer itself/, "checkbox");
  await click(view, label);
}

test("a verified check posts no camera or command and still requires choosing Save printer", async () => {
  const pending = deferred<Response>();
  const view = mount({ routes: { [checkNew]: () => pending.promise, [create]: () => status(201) } });
  await readyAdd(view);
  await submit(view, "Check connection");
  const heading = await view.screen.findByRole("heading", { name: "Checking the printer…" });
  expect(view.doc.activeElement).toBe(heading);
  expect(view.sent(create)).toEqual([]);
  pending.resolve(mode("on"));
  await click(view, "Save printer");
  await closed(view);
  expect(view.sent(checkNew)).toEqual([
    {
      model: "x1",
      name: "Bench",
      location: "Lab",
      address: "bench.invalid",
      serial: "invented-serial",
      token: "invented-code",
    },
  ]);
  expect(view.sent(create)).toEqual([
    {
      model: "x1",
      name: "Bench",
      location: "Lab",
      address: "bench.invalid",
      serial: "invented-serial",
      token: "invented-code",
      camera: "rtsp://camera.invalid/private",
      bambu_controls: "verified",
    },
  ]);
});

test("Off offers monitoring only and rechecks the very same draft; certificate refusal leaves it editable", async () => {
  const view = mount({ routes: { [checkNew]: () => mode("off") } });
  await readyAdd(view);
  await submit(view, "Check connection");
  expect(await view.screen.findByRole("button", { name: "Continue monitoring only" })).toHaveProperty(
    "disabled",
    false,
  );
  expect(view.screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
  view.route(checkNew, () => Response.json({ error: "bambu_certificate" }, { status: 422 }));
  await click(view, "Check again");
  await error(view, "bambuCertificate");
  expect(view.screen.getByLabelText("Serial number")).toHaveProperty("value", "invented-serial");
  expect(view.sent(checkNew)[1]).toEqual(view.sent(checkNew)[0]);
  expect(view.sent(create)).toEqual([]);
});

test("malformed and lost Bambu checks cannot be saved as monitoring or manual", async () => {
  const view = mount({ routes: { [checkNew]: () => mode("unexpected") } });
  await readyAdd(view);
  await submit(view, "Check connection");
  await error(view, "checkUnusable");
  expect(view.screen.queryByRole("button", { name: /Save for monitoring|I checked Developer Mode/ })).toBeNull();
  view.route(checkNew, () => Promise.reject(new Error("Fixture connection lost")));
  await submit(view, "Check connection");
  await error(view, "checkLost");
  expect(view.screen.getByLabelText("LAN access code")).toHaveProperty("value", "invented-code");
});

test("manual consent must be explicit and a stale save requires a new status check", async () => {
  const view = mount({
    routes: {
      [checkNew]: () => mode("unverified"),
      [create]: () => Response.json({ error: "printer_changed" }, { status: 409 }),
    },
  });
  await readyAdd(view);
  await submit(view, "Check connection");
  await manual(view, "Save and allow controls");
  await error(view, "printerChanged");
  expect(view.sent(create)).toEqual([expect.objectContaining({ bambu_controls: "manual" })]);
  expect(view.screen.getByLabelText("Address")).toHaveProperty("value", "bench.invalid");
  await submit(view, "Check connection");
  await click(view, "I checked Developer Mode");
  expect(view.screen.getByRole("button", { name: "Save and allow controls" })).toHaveProperty("disabled", true);
});

test("metadata-only edit never probes or resubmits saved manual consent", async () => {
  const view = readyEdit({ [save]: () => status(204) });
  expect(await view.screen.findByLabelText("Serial number")).toHaveProperty("value", "fixture-serial");
  expect(view.screen.getByLabelText("LAN access code")).toHaveProperty("value", "");
  enter(view, "Printer name", "Renamed");
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(checkSaved)).toEqual([]);
  expect(view.sent(save)).toEqual([
    {
      name: "Renamed",
      address: local.address,
      location: "Lab",
      serial: "fixture-serial",
      token: "",
      model: "x1",
      connection_revision: "old-connection",
    },
  ]);
});

test("choosing monitoring only is staged and survives a failed recheck", async () => {
  const view = readyEdit({
    [save]: () => status(204),
    [checkSaved]: () => Response.json({ error: "bambu_certificate" }, { status: 422 }),
  });
  await click(view, "Return to monitoring only");
  expect(view.sent(save)).toEqual([]);
  await click(view, "Recheck controls");
  await error(view, "bambuCertificate");
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(save)).toEqual([expect.objectContaining({ bambu_controls: "monitoring_only" })]);
});

test("a changed address drops staged manual permission; confirming only stages a write", async () => {
  const printer = { ...checkedPrinter, bambu_controls: "monitoring_only" } satisfies Printer;
  const view = readyEdit({ [save]: () => status(204) }, printer);
  await manual(view, "Allow controls");
  expect(view.sent(save)).toEqual([]);
  enter(view, "Address", "new.invalid");
  await view.control.updateComplete;
  expect(view.screen.getByRole("region", { name: "Controls" }).dataset["controlState"]).toBe("unchecked");
  expect(view.screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(save)).toEqual([
    expect.objectContaining({ address: "new.invalid", bambu_controls: "monitoring_only" }),
  ]);
});

test("editing a new address rechecks the draft but binds it to the saved revision", async () => {
  const view = readyEdit({ [checkSaved]: () => mode("unverified"), [save]: () => status(204) });
  await view.screen.findByRole("heading", { name: "Edit printer" });
  enter(view, "Address", "new.invalid");
  enter(view, "Serial number", "new-serial");
  enter(view, "LAN access code", "new-code");
  await click(view, "Recheck controls");
  await manual(view, "Allow controls");
  view.update({ ...checkedPrinter, connection_revision: "new-connection", address: "new.invalid" });
  await submit(view, "Save changes");
  await closed(view);
  const binding = {
    connection_revision: "old-connection",
    address: "new.invalid",
    serial: "new-serial",
    token: "new-code",
  };
  expect(view.sent(checkSaved)).toEqual([expect.objectContaining(binding)]);
  expect(view.sent(save)).toEqual([expect.objectContaining({ ...binding, bambu_controls: "manual" })]);
});

test("definite fleet Off closes an open confirmation and overrides the pending same-binding result", async () => {
  const pending = deferred<Response>();
  const view = readyEdit({ [checkSaved]: () => pending.promise });
  await click(view, "Recheck controls");
  view.update({ ...checkedPrinter, developer_mode: "off", bambu_controls: "monitoring_only" });
  await view.control.updateComplete;
  pending.resolve(mode("unverified"));
  expect(await view.screen.findByRole("heading", { name: "Developer Mode is off" })).toBeInstanceOf(HTMLElement);
  await click(view, "Cancel");
  expect(view.screen.getByRole("region", { name: "Controls" }).dataset["controlState"]).toBe("off");
  expect(view.screen.queryByRole("button", { name: "I checked Developer Mode" })).toBeNull();
});

test("cancelling a pending edit check keeps a staged withdrawal and aborts its request", async () => {
  const pending = deferred<Response>();
  let signal: AbortSignal | null | undefined;
  const view = readyEdit({
    [checkSaved]: (init) => {
      signal = init.signal;
      return pending.promise;
    },
    [save]: () => status(204),
  });
  await click(view, "Return to monitoring only");
  await click(view, "Recheck controls");
  await waitFor(() => expect(signal?.aborted).toBe(false));
  await click(view, "Cancel");
  expect(signal?.aborted).toBe(true);
  pending.resolve(mode("on"));
  await submit(view, "Save changes");
  await closed(view);
  expect(view.sent(save)).toEqual([expect.objectContaining({ bambu_controls: "monitoring_only" })]);
});
