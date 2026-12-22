import { loginPath } from "../../sign-in/flow";
import type { PrinterDraft } from "./bambu-setup";

export const locationMaxLength = 80;

/** What a refused add, edit, or remove means to a person. Pure, so it is tested without a browser. */
export const notices = {
  unreachable: "The printer could not be reached. Nothing was saved.",
  needsKey: "Moonraker authorization is on. Enter the API key.",
  keyRefused: "The printer refused that key. Check it and try again.",
  needsSerial: "Enter the printer's serial number.",
  bambuCertificate:
    "Prism3D could not verify the Bambu printer's certificate. Check the printer's address and serial number.",
  newBambuCode: "Enter the LAN access code for the new address. The saved code is only used at the old address.",
  newPrusaLinkKey: "Enter the PrusaLink API key for the new address or forget the saved key.",
  needsPrusaLinkKey: "This printer requires a PrusaLink API key. Enter it and try again.",
  developerMode:
    "The printer is not in Developer Mode. Turn on LAN Only mode and Developer Mode on the printer, then try again.",
  developerModeUnverified:
    "Prism3D received status but could not verify Developer Mode. Check LAN Only and Developer Mode on the printer and recheck controls.",
  monitoringOnly: "Printer controls are unavailable while this printer is monitoring only.",
  automaticUnavailable: "Automatic printer controls are unavailable until Prism3D verifies Developer Mode.",
  silent: "The printer answered but sent no status. Check the serial number.",
  badCamera:
    "Check the camera address and format. Use RTSP, HTTP or HTTPS for a stream and HTTP or HTTPS for JPEG snapshots. Nothing was saved.",
  usbCamera:
    "USB camera unavailable. Check its connection to the Prism3D host, then refresh the list and try again. Nothing was saved.",
  badLocation: `Enter a location of ${locationMaxLength} characters or fewer. Nothing was saved.`,
  invalid: "Check the name, model, and address. Nothing was saved.",
  lost: "The connection was lost. Check the printer list before trying again.",
  printerChanged: "The printer connection changed. Reopen Edit printer and check the connection again.",
  checkUnusable: "The printer check did not return a usable result. Check again before saving.",
  checkLost: "The connection was lost before the printer check finished. Try the check again.",
  powerUnconfirmed: "Could not confirm the power change. Check the plug before trying again.",
  unread: "The printer list could not be read.",
  failed: "Prism3D could not save that. Try again.",
  signedOut: "Your session ended. Sign in again to continue.",
  gone: "That printer was already removed.",
  noModels: "Printer models could not be loaded, so this printer will use the plain drawing.",
  controlRefused: (name: string) => `${name} did not accept that. The card shows what it is doing now.`,
  noLight: (name: string) => `${name} has no light Prism3D can switch.`,
  noAnswer: (name: string) => `${name} did not answer. Nothing was changed.`,
  idleOnly: "Temperatures can be set when the printer is idle.",
  heaterFault: "Only Off while the heater reports a fault.",
  outOfRange: "That temperature is outside what this heater allows.",
  noHeater: (name: string) => `${name} does not let Prism3D set that heater.`,
  fanOutOfRange: "A fan's speed goes from 0 to 100%.",
  noFan: (name: string) => `${name} does not let Prism3D set that fan.`,
  airDuctIdleOnly: "The air duct can be switched when the printer is idle.",
  noAirDuct: (name: string) => `${name} does not let Prism3D switch its air duct to that mode.`,
  jogIdleOnly: "The toolhead can be moved when the printer is idle.",
  notHomed: "Home the printer before moving it.",
  cold: "The nozzle is too cold to extrude or retract.",
  outOfBounds: "That move would leave the build volume.",
  noJog: (name: string) => `${name} does not let Prism3D move its toolhead.`,
};

/** Which fixed notice a message is, so a form can name it in `data-error` for a test. */
export function noticeName(notice: string | null | undefined) {
  return Object.entries(notices).find(([, text]) => text === notice)?.[0];
}

export type Outcome = { ok: true } | { ok: false; notice: string; gone?: boolean };

/** The form's fields as a JSON body. Named fields become booleans; everything else stays a string. */
export function formJson(form: HTMLFormElement, booleans: string[] = []) {
  const body: Record<string, string | boolean> = {};
  for (const [key, value] of new FormData(form)) {
    body[key] = booleans.includes(key) ? value === "1" || value === "true" : String(value);
  }
  return body;
}

function cameraSelection(draft: Record<string, string | boolean>) {
  if (draft["camera_source"] === "specific") draft["camera_source"] = `uid:${draft["camera_uid"]}`;
  if (draft["camera_source"] === "usb") {
    if (draft["usb_id"]) draft["camera_source"] = `usb:${draft["usb_id"]}`;
    else delete draft["camera_source"];
  }
  // PrusaLink and Bambu use a URL or their default, not a Moonraker source.
  if (draft["camera_source"] === "local") {
    if (String(draft["initial_camera_source"]).startsWith("usb:") && !String(draft["camera"] ?? "").trim())
      draft["forget_camera"] = true;
    delete draft["camera_source"];
  }
  // An unrelated edit from a stale tab must not turn a disabled feed back on.
  if (draft["camera_source"] === draft["initial_camera_source"]) delete draft["camera_source"];
  delete draft["initial_camera_source"];
  delete draft["camera_uid"];
  delete draft["usb_id"];
}

/** Send only explicit changes to the printer's saved camera settings. */
export function printerDraft(form: HTMLFormElement): PrinterDraft {
  const draft = formJson(form, ["forget_token", "forget_camera", "forget_snapshot_url"]);
  if (!draft["camera"] && !draft["forget_camera"]) delete draft["camera"];
  if (!draft["snapshot_url"]) delete draft["snapshot_url"];
  cameraSelection(draft);
  if (draft["camera_rotation"] !== undefined) {
    return { ...draft, camera_rotation: draft["camera_rotation"] === "" ? null : Number(draft["camera_rotation"]) };
  }
  return draft;
}

/** Why the service refused to save a printer, by the reason it gave. */
const refusals: Record<string, string> = {
  token: notices.needsKey,
  token_refused: notices.keyRefused,
  new_bambu_access_code: notices.newBambuCode,
  new_prusalink_key: notices.newPrusaLinkKey,
  prusalink_key_required: notices.needsPrusaLinkKey,
  serial: notices.needsSerial,
  bambu_certificate: notices.bambuCertificate,
  developer_mode: notices.developerMode,
  developer_mode_unverified: notices.developerModeUnverified,
  silent: notices.silent,
  unreachable: notices.unreachable,
  camera: notices.badCamera,
  camera_rotation: "Choose a camera rotation of 0°, 90°, 180° or 270°.",
  usb_camera: notices.usbCamera,
  location: notices.badLocation,
};

export function savedOutcome(status: number, error: string | undefined): Outcome {
  if (status >= 200 && status < 300) return { ok: true };
  if (status === 401) return { ok: false, notice: notices.signedOut };
  if (status === 404) return { ok: false, notice: notices.gone, gone: true };
  if (status === 409 && error === "printer_changed") return { ok: false, notice: notices.printerChanged };
  if (status === 422) return { ok: false, notice: refusals[error ?? "unreachable"] ?? notices.invalid };
  return { ok: false, notice: notices.failed };
}

/** A removed printer's jobs stay, unlinked, so nothing refuses a removal but a failure. */
export function removedOutcome(status: number): Outcome {
  if ((status >= 200 && status < 300) || status === 404) return { ok: true };
  if (status === 401) return { ok: false, notice: notices.signedOut };
  return { ok: false, notice: notices.failed };
}

export function controlOutcome(status: number, error: string | undefined, name: string): Outcome {
  if (status >= 200 && status < 300) return { ok: true };
  if (status === 401) return { ok: false, notice: notices.signedOut };
  if (status === 404) return { ok: false, notice: notices.gone, gone: true };
  if (status === 409 && error === "bambu_controls") return { ok: false, notice: notices.monitoringOnly };
  if (status === 409 && error === "bambu_automatic") return { ok: false, notice: notices.automaticUnavailable };
  if (status === 409 && error === "unsupported") return { ok: false, notice: notices.noLight(name) };
  if (status === 409) return { ok: false, notice: notices.controlRefused(name) };
  if (status === 503 && error === "bambu_certificate") return { ok: false, notice: notices.bambuCertificate };
  if (status === 503) return { ok: false, notice: notices.noAnswer(name) };
  return { ok: false, notice: notices.failed };
}

/** What a refused temperature means. Other refusals read as for the other controls. */
export function temperatureOutcome(status: number, error: string | undefined, name: string): Outcome {
  if (status === 409 && error === "printing") return { ok: false, notice: notices.idleOnly };
  if (status === 422 && error === "out_of_range") return { ok: false, notice: notices.outOfRange };
  if (status === 422 && error === "heater_fault") return { ok: false, notice: notices.heaterFault };
  if ((status === 422 && error === "heater") || (status === 409 && error === "unsupported")) {
    return { ok: false, notice: notices.noHeater(name) };
  }
  return controlOutcome(status, error, name);
}

/** What a refused fan speed means. Other refusals read as for the other controls. */
export function fanOutcome(status: number, error: string | undefined, name: string): Outcome {
  if (status === 422 && error === "out_of_range") return { ok: false, notice: notices.fanOutOfRange };
  if ((status === 422 && error === "fan") || (status === 409 && error === "unsupported")) {
    return { ok: false, notice: notices.noFan(name) };
  }
  return controlOutcome(status, error, name);
}

/** What a refused air duct mode means. Other refusals read as for the other controls. */
export function airDuctOutcome(status: number, error: string | undefined, name: string): Outcome {
  if (status === 409 && error === "printing") return { ok: false, notice: notices.airDuctIdleOnly };
  if ((status === 422 && error === "air_duct") || (status === 409 && error === "unsupported")) {
    return { ok: false, notice: notices.noAirDuct(name) };
  }
  return controlOutcome(status, error, name);
}

/** What a refused move or Home means. Other refusals read as for the other controls. */
export function jogOutcome(status: number, error: string | undefined, name: string): Outcome {
  if (status === 409 && error === "printing") return { ok: false, notice: notices.jogIdleOnly };
  if (status === 409 && error === "not_homed") return { ok: false, notice: notices.notHomed };
  if (status === 409 && error === "cold") return { ok: false, notice: notices.cold };
  if (status === 422 && error === "out_of_range") return { ok: false, notice: notices.outOfBounds };
  if ((status === 422 && error === "jog") || (status === 409 && error === "unsupported")) {
    return { ok: false, notice: notices.noJog(name) };
  }
  return controlOutcome(status, error, name);
}

/**
 * Sends JSON. The server accepts no form posts on these routes, so another site cannot
 * submit one. A 401 sends the person to sign in. `null` means the request never arrived.
 */
export async function send(
  url: string,
  init: { method: string; body?: unknown; keepalive?: boolean },
): Promise<{ status: number; error?: string | undefined } | null> {
  try {
    const response = await fetch(url, {
      method: init.method,
      credentials: "same-origin",
      headers:
        init.body === undefined
          ? { Accept: "application/json" }
          : { Accept: "application/json", "Content-Type": "application/json" },
      ...(init.body === undefined ? {} : { body: JSON.stringify(init.body) }),
      ...(init.keepalive === undefined ? {} : { keepalive: init.keepalive }),
    });
    if (response.status === 401) window.location.assign(loginPath(window.location.pathname));
    const body = response.ok ? null : ((await response.json().catch(() => null)) as { error?: string } | null);
    return { status: response.status, error: body?.error };
  } catch {
    return null;
  }
}
