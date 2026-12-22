import { describe, expect, test } from "bun:test";
import { fakeApi } from "../../../__tests__/fake-api";
import { nth } from "../../../__tests__/items";
import {
  airDuctOutcome,
  controlOutcome,
  fanOutcome,
  formJson,
  jogOutcome,
  notices,
  removedOutcome,
  savedOutcome,
  send,
  temperatureOutcome,
} from "../requests";

describe("what a refused write means", () => {
  test("a refused save says why and keeps the form open", () => {
    expect(savedOutcome(204, undefined)).toEqual({ ok: true });
    expect(savedOutcome(422, "token")).toEqual({ ok: false, notice: notices.needsKey });
    expect(savedOutcome(422, "token_refused")).toEqual({ ok: false, notice: notices.keyRefused });
    expect(savedOutcome(422, "new_bambu_access_code")).toEqual({ ok: false, notice: notices.newBambuCode });
    expect(savedOutcome(422, "new_prusalink_key")).toEqual({ ok: false, notice: notices.newPrusaLinkKey });
    expect(savedOutcome(422, "prusalink_key_required")).toEqual({ ok: false, notice: notices.needsPrusaLinkKey });
    expect(savedOutcome(422, "serial")).toEqual({ ok: false, notice: notices.needsSerial });
    expect(savedOutcome(422, "developer_mode")).toEqual({ ok: false, notice: notices.developerMode });
    expect(savedOutcome(422, "developer_mode_unverified")).toEqual({
      ok: false,
      notice: notices.developerModeUnverified,
    });
    expect(savedOutcome(409, "printer_changed")).toEqual({ ok: false, notice: notices.printerChanged });
    expect(savedOutcome(422, "silent")).toEqual({ ok: false, notice: notices.silent });
    expect(savedOutcome(422, "unreachable")).toEqual({ ok: false, notice: notices.unreachable });
    expect(savedOutcome(422, undefined)).toEqual({ ok: false, notice: notices.unreachable });
    expect(savedOutcome(422, "model")).toEqual({ ok: false, notice: notices.invalid });
    expect(savedOutcome(401, undefined)).toEqual({ ok: false, notice: notices.signedOut });
    expect(savedOutcome(404, undefined)).toMatchObject({ ok: false, gone: true });
    expect(savedOutcome(500, undefined)).toEqual({ ok: false, notice: notices.failed });
  });

  test("a printer already gone counts as removed, and a failure says so", () => {
    expect(removedOutcome(204)).toEqual({ ok: true });
    expect(removedOutcome(404)).toEqual({ ok: true });
    expect(removedOutcome(401)).toEqual({ ok: false, notice: notices.signedOut });
    expect(removedOutcome(500)).toEqual({ ok: false, notice: notices.failed });
  });
});

describe("what a refused control means", () => {
  test("each refusal names the printer and says what happened", () => {
    expect(controlOutcome(204, undefined, "U1")).toEqual({ ok: true });
    expect(controlOutcome(409, "bambu_controls", "U1")).toEqual({ ok: false, notice: notices.monitoringOnly });
    expect(controlOutcome(409, "bambu_automatic", "U1")).toEqual({ ok: false, notice: notices.automaticUnavailable });
    expect(controlOutcome(409, "refused", "U1")).toEqual({ ok: false, notice: notices.controlRefused("U1") });
    expect(controlOutcome(409, "unsupported", "U1")).toEqual({ ok: false, notice: notices.noLight("U1") });
    expect(controlOutcome(503, "bambu_certificate", "X1C")).toEqual({ ok: false, notice: notices.bambuCertificate });
    expect(controlOutcome(503, "unreachable", "U1")).toEqual({ ok: false, notice: notices.noAnswer("U1") });
    expect(controlOutcome(404, undefined, "U1")).toMatchObject({ ok: false, gone: true });
    expect(controlOutcome(401, undefined, "U1")).toEqual({ ok: false, notice: notices.signedOut });
    expect(controlOutcome(500, undefined, "U1")).toEqual({ ok: false, notice: notices.failed });
  });
});

describe("sending a write", () => {
  test("sends JSON and reads the refusal reason", async () => {
    const api = fakeApi({ "POST /api/printers": { status: 422, body: { error: "token" } } });
    const result = await send("/api/printers", { method: "POST", body: { name: "U1" } });
    expect(result).toEqual({ status: 422, error: "token" });
    expect(nth(api.sent("POST", "/api/printers"), 0).body).toEqual({ name: "U1" });
  });

  test("sends a signed-out caller to sign in and returns to this page", async () => {
    window.history.replaceState(null, "", "/settings");
    const api = fakeApi({ "DELETE /api/printers/1": { status: 401 } });
    expect(await send("/api/printers/1", { method: "DELETE" })).toEqual({ status: 401, error: undefined });
    expect(api.navigations()).toEqual(["/login?next=%2Fsettings"]);
  });

  test("returns nothing when the request never arrived", async () => {
    fakeApi({
      "POST /api/printers": () => {
        throw new Error("offline");
      },
    });
    expect(await send("/api/printers", { method: "POST", body: {} })).toBeNull();
  });

  test("turns a form into JSON, with named fields as booleans", () => {
    const form = document.createElement("form");
    form.innerHTML = `<input name="name" value="U1"><input name="forget_token" value="1">`;
    expect(formJson(form, ["forget_token"])).toEqual({ name: "U1", forget_token: true });
    expect(formJson(form)).toEqual({ name: "U1", forget_token: "1" });
  });
});

describe("a temperature refusal", () => {
  test("says temperatures wait for an idle printer, or that the value is out of range", () => {
    expect(temperatureOutcome(409, "printing", "U1")).toEqual({ ok: false, notice: notices.idleOnly });
    expect(temperatureOutcome(422, "out_of_range", "U1")).toEqual({ ok: false, notice: notices.outOfRange });
    expect(temperatureOutcome(422, "heater_fault", "U1")).toEqual({ ok: false, notice: notices.heaterFault });
    expect(temperatureOutcome(204, undefined, "U1")).toEqual({ ok: true });
    expect(temperatureOutcome(503, "unreachable", "U1")).toEqual({ ok: false, notice: notices.noAnswer("U1") });
    expect(temperatureOutcome(422, "heater", "U1")).toEqual({ ok: false, notice: notices.noHeater("U1") });
    expect(temperatureOutcome(409, "unsupported", "U1")).toEqual({ ok: false, notice: notices.noHeater("U1") });
  });

  test("a refused fan speed says why", () => {
    expect(fanOutcome(204, undefined, "H2C")).toEqual({ ok: true });
    expect(fanOutcome(422, "out_of_range", "H2C")).toEqual({ ok: false, notice: notices.fanOutOfRange });
    expect(fanOutcome(422, "fan", "H2C")).toEqual({ ok: false, notice: notices.noFan("H2C") });
    expect(fanOutcome(409, "unsupported", "H2C")).toEqual({ ok: false, notice: notices.noFan("H2C") });
    expect(fanOutcome(503, "unreachable", "H2C")).toEqual({ ok: false, notice: notices.noAnswer("H2C") });
  });

  test("a refused air duct mode says why", () => {
    expect(airDuctOutcome(204, undefined, "H2C")).toEqual({ ok: true });
    expect(airDuctOutcome(409, "printing", "H2C")).toEqual({ ok: false, notice: notices.airDuctIdleOnly });
    expect(airDuctOutcome(422, "air_duct", "H2C")).toEqual({ ok: false, notice: notices.noAirDuct("H2C") });
    expect(airDuctOutcome(409, "refused", "H2C")).toEqual({ ok: false, notice: notices.controlRefused("H2C") });
  });

  test("a refused move or Home says why", () => {
    expect(jogOutcome(204, undefined, "X1C")).toEqual({ ok: true });
    expect(jogOutcome(409, "printing", "X1C")).toEqual({ ok: false, notice: notices.jogIdleOnly });
    expect(jogOutcome(409, "not_homed", "X1C")).toEqual({ ok: false, notice: notices.notHomed });
    expect(jogOutcome(409, "cold", "X1C")).toEqual({ ok: false, notice: notices.cold });
    expect(jogOutcome(422, "out_of_range", "X1C")).toEqual({ ok: false, notice: notices.outOfBounds });
    expect(jogOutcome(422, "jog", "X1C")).toEqual({ ok: false, notice: notices.noJog("X1C") });
    expect(jogOutcome(409, "unsupported", "X1C")).toEqual({ ok: false, notice: notices.noJog("X1C") });
    expect(jogOutcome(409, "refused", "X1C")).toEqual({ ok: false, notice: notices.controlRefused("X1C") });
  });
});
