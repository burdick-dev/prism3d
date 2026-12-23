import { expect, test } from "bun:test";
import {
  airDuctOutcome,
  controlOutcome,
  fanOutcome,
  jogOutcome,
  noticeName,
  notices,
  removedOutcome,
  savedOutcome,
  temperatureOutcome,
} from "../requests";

test.each([
  [422, "token", "needsKey"],
  [422, "token_refused", "keyRefused"],
  [422, "new_bambu_access_code", "newBambuCode"],
  [422, "new_prusalink_key", "newPrusaLinkKey"],
  [422, "prusalink_key_required", "needsPrusaLinkKey"],
  [422, "serial", "needsSerial"],
  [422, "developer_mode", "developerMode"],
  [422, "developer_mode_unverified", "developerModeUnverified"],
  [422, "silent", "silent"],
  [422, "unreachable", "unreachable"],
  [422, undefined, "unreachable"],
  [422, "model", "invalid"],
  [422, "camera", "badCamera"],
  [422, "usb_camera", "usbCamera"],
  [422, "location", "badLocation"],
  [422, "bambu_certificate", "bambuCertificate"],
  [401, undefined, "signedOut"],
  [409, "printer_changed", "printerChanged"],
  [500, undefined, "failed"],
] as const)("a refused save maps HTTP %i and %s to %s", (status, reason, notice) => {
  expect(savedOutcome(status, reason)).toEqual({ ok: false, notice: notices[notice] });
});

test("success closes a draft, while disappearance and refusal remain distinct", () => {
  expect(savedOutcome(204, undefined)).toEqual({ ok: true });
  expect(savedOutcome(404, undefined)).toEqual({ ok: false, notice: notices.gone, gone: true });
  expect(savedOutcome(422, "camera_rotation")).toEqual({
    ok: false,
    notice: "Choose a camera rotation of 0°, 90°, 180° or 270°.",
  });
  expect(noticeName(notices.needsKey)).toBe("needsKey");
  expect(noticeName(notices.noLight("Atlas"))).toBeUndefined();
  expect(noticeName(null)).toBeUndefined();
});

test("removal is idempotent but a lost session is not a successful removal", () => {
  expect(removedOutcome(204)).toEqual({ ok: true });
  expect(removedOutcome(404)).toEqual({ ok: true });
  expect(removedOutcome(401)).toEqual({ ok: false, notice: notices.signedOut });
  expect(removedOutcome(500)).toEqual({ ok: false, notice: notices.failed });
});

const name = "Atlas";
test.each([
  [401, undefined, notices.signedOut],
  [500, undefined, notices.failed],
  [409, "bambu_controls", notices.monitoringOnly],
  [409, "bambu_automatic", notices.automaticUnavailable],
  [409, "unsupported", notices.noLight(name)],
  [409, "refused", notices.controlRefused(name)],
  [503, "bambu_certificate", notices.bambuCertificate],
  [503, "unreachable", notices.noAnswer(name)],
] as const)("a control refusal distinguishes HTTP %i and %s", (status, reason, notice) => {
  expect(controlOutcome(status, reason, name)).toEqual({ ok: false, notice });
});

test("only actual control success counts as success; a missing printer is marked gone", () => {
  expect(controlOutcome(204, undefined, name)).toEqual({ ok: true });
  expect(controlOutcome(404, undefined, name)).toEqual({ ok: false, notice: notices.gone, gone: true });
});

test.each([
  [temperatureOutcome, 409, "printing", notices.idleOnly],
  [temperatureOutcome, 422, "out_of_range", notices.outOfRange],
  [temperatureOutcome, 422, "heater_fault", notices.heaterFault],
  [temperatureOutcome, 422, "heater", notices.noHeater(name)],
  [temperatureOutcome, 409, "unsupported", notices.noHeater(name)],
  [temperatureOutcome, 503, "unreachable", notices.noAnswer(name)],
  [fanOutcome, 422, "out_of_range", notices.fanOutOfRange],
  [fanOutcome, 422, "fan", notices.noFan(name)],
  [fanOutcome, 409, "unsupported", notices.noFan(name)],
  [fanOutcome, 503, "unreachable", notices.noAnswer(name)],
  [airDuctOutcome, 409, "printing", notices.airDuctIdleOnly],
  [airDuctOutcome, 422, "air_duct", notices.noAirDuct(name)],
  [airDuctOutcome, 409, "unsupported", notices.noAirDuct(name)],
  [airDuctOutcome, 409, "refused", notices.controlRefused(name)],
  [jogOutcome, 409, "printing", notices.jogIdleOnly],
  [jogOutcome, 409, "not_homed", notices.notHomed],
  [jogOutcome, 409, "cold", notices.cold],
  [jogOutcome, 422, "out_of_range", notices.outOfBounds],
  [jogOutcome, 422, "jog", notices.noJog(name)],
  [jogOutcome, 409, "unsupported", notices.noJog(name)],
  [jogOutcome, 409, "refused", notices.controlRefused(name)],
] as const)("specific actuator refusals stay distinct: %#", (decode, status, reason, notice) => {
  expect(decode(status, reason, name)).toEqual({ ok: false, notice });
});

test.each([temperatureOutcome, fanOutcome, airDuctOutcome, jogOutcome])(
  "an accepted actuator change succeeds: %#",
  (decode) => {
    expect(decode(204, undefined, name)).toEqual({ ok: true });
  },
);
