import { availableControls, type Control, type Printer } from "./printers";
import { keys, workshopClient } from "./query";
import {
  airDuctOutcome,
  controlOutcome,
  fanOutcome,
  jogOutcome,
  notices,
  type Outcome,
  removedOutcome,
  savedOutcome,
  send,
  temperatureOutcome,
} from "./requests";

/** Each write to a printer, as the outcome a person sees. A request that never arrived is "lost". */

const lost: Outcome = { ok: false, notice: notices.lost };

export async function addPrinter(body: unknown): Promise<Outcome> {
  const sent = await send("/api/printers", { method: "POST", body });
  return sent ? savedOutcome(sent.status, sent.error) : lost;
}

export async function savePrinter(id: string, body: unknown): Promise<Outcome> {
  const sent = await send(`/api/printers/${id}`, { method: "POST", body });
  return sent ? savedOutcome(sent.status, sent.error) : lost;
}

export async function removePrinter(printer: Printer): Promise<Outcome> {
  const sent = await send(`/api/printers/${printer.id}`, { method: "DELETE" });
  return sent ? removedOutcome(sent.status) : lost;
}

/** `keepalive` lets the request finish while the page is closing. */
export async function controlPrinter(
  printer: Printer,
  control: Control,
  { keepalive = false, automatic = false } = {},
): Promise<Outcome> {
  const sent = await sendControl(printer, { control }, { automatic, keepalive });
  return sent ? controlOutcome(sent.status, sent.error, printer.name) : lost;
}

/** A queued camera command must still match the latest known binding when it is sent. */
export async function controlCameraLight(printer: Printer, control: "light_on" | "light_off", keepalive: boolean) {
  const current = currentCameraPrinter(printer);
  return current && availableControls(current).automatic
    ? controlPrinter(current, control, { automatic: true, keepalive })
    : null;
}

function currentCameraPrinter(printer: Printer) {
  const binding = cameraLightBinding(printer);
  if (!binding) return;
  const fleet = workshopClient.getQueryData<Printer[]>(keys.printers);
  return fleet?.find((each) => each.id === printer.id && cameraLightBinding(each) === binding);
}

function cameraLightBinding(printer: Printer) {
  const { protocol } = printer.model;
  // The controls endpoint takes only an ID. This check can reject observed replacements, not unseen ones.
  if (protocol !== "bambu") return protocol;
  return printer.connection_revision && `bambu:${printer.connection_revision}`;
}

/** Sets a heater's target: a toolhead's label, `bed`, or `chamber`; 0 turns it off. */
export async function setTemperature(printer: Printer, heater: string, target: number): Promise<Outcome> {
  const body = { control: "set_temperature", heater, target };
  const sent = await sendControl(printer, body);
  return sent ? temperatureOutcome(sent.status, sent.error, printer.name) : lost;
}

export async function setFan(printer: Printer, fan: string, percent: number): Promise<Outcome> {
  const body = { control: "set_fan", fan, percent };
  const sent = await sendControl(printer, body);
  return sent ? fanOutcome(sent.status, sent.error, printer.name) : lost;
}

export async function setAirDuct(printer: Printer, mode: number): Promise<Outcome> {
  const body = { control: "set_air_duct", mode };
  const sent = await sendControl(printer, body);
  return sent ? airDuctOutcome(sent.status, sent.error, printer.name) : lost;
}

/** Says the plate is clear after a job ended, so the card returns to Idle. */
/** Says which ended job's plate is clear, by its end time, so a late request cannot clear a later one. */
export async function clearPlate(printer: Printer): Promise<Outcome> {
  const body = { ended_at: printer.job_ended_at ?? null };
  const sent = await send(`/api/printers/${printer.id}/plate-cleared`, { method: "POST", body });
  return sent ? controlOutcome(sent.status, sent.error, printer.name) : lost;
}

export type Axis = "x" | "y" | "z" | "e";

/** Moves one axis by `distance` millimeters; on E, positive extrudes. */
export async function jog(printer: Printer, axis: Axis, distance: number): Promise<Outcome> {
  const body = { control: "jog", axis, distance };
  const sent = await sendControl(printer, body);
  return sent ? jogOutcome(sent.status, sent.error, printer.name) : lost;
}

export async function home(printer: Printer): Promise<Outcome> {
  const sent = await sendControl(printer, { control: "home" });
  return sent ? jogOutcome(sent.status, sent.error, printer.name) : lost;
}

function sendControl(printer: Printer, body: object, { automatic = false, keepalive = false } = {}) {
  return send(`/api/printers/${printer.id}/controls`, {
    method: "POST",
    keepalive,
    body: printer.model.protocol === "bambu" ? { ...body, automatic } : body,
  });
}
