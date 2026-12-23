import type { BrowserRuntime, Mutation, RequestContext } from "@prism3d/shared/runtime";
import { availableControls, type Control, type Printer } from "./printers";
import {
  airDuctOutcome,
  controlOutcome,
  fanOutcome,
  jogOutcome,
  notices,
  type Outcome,
  removedOutcome,
  temperatureOutcome,
} from "./requests";
import { printersOwner, printersResource } from "./resources";
import { record, text } from "./wire";

type Decode = (status: number, error: string | undefined, name: string) => Outcome;
type Request = {
  printer: Printer;
  path: "" | "/controls" | "/plate-cleared";
  method: "POST" | "DELETE";
  body?: object;
  keepalive?: boolean;
  /** Automatic work can be queued behind a user write. Check the binding at dispatch too. */
  stillCurrent?: () => boolean;
  decode: Decode;
};

const lost: Outcome = { ok: false, notice: notices.lost };

function setup(request: Request): RequestInit {
  return {
    method: request.method,
    headers: request.body
      ? { Accept: "application/json", "Content-Type": "application/json" }
      : { Accept: "application/json" },
    ...(request.body ? { body: JSON.stringify(request.body) } : {}),
    ...(request.keepalive === undefined ? {} : { keepalive: request.keepalive }),
  };
}

async function write(command: Request, context: RequestContext): Promise<Outcome> {
  if (command.stillCurrent && !command.stillCurrent()) return lost;
  const response = await context.request(`${encodeURIComponent(command.printer.id)}${command.path}`, setup(command));
  const value: unknown = response.ok ? null : await response.json().catch(() => null);
  const error = record(value) ? value["error"] : undefined;
  return command.decode(response.status, text(error) ? error : undefined, command.printer.name);
}

const printerCommand: Mutation<Request, Outcome> = {
  owner: printersOwner,
  record: ({ printer }) => ["printer", printer.id],
  write,
  effects(outcome, request, cache) {
    if (request.keepalive || (request.stillCurrent && !request.stillCurrent())) return;
    if (request.decode === controlOutcome || outcome.ok || outcome.gone) cache.invalidate(printersResource.key);
  },
};

function request(runtime: BrowserRuntime, options: Request) {
  return runtime.mutate(printerCommand, options).catch(() => lost);
}

function control(
  runtime: BrowserRuntime,
  printer: Printer,
  body: object,
  decode: Decode,
  options: { keepalive?: boolean; stillCurrent?: () => boolean } = {},
) {
  const automatic = options.stillCurrent !== undefined;
  return request(runtime, {
    printer,
    path: "/controls",
    method: "POST",
    body: printer.model.protocol === "bambu" ? { ...body, automatic } : body,
    decode,
    ...options,
  });
}

export function removePrinter(runtime: BrowserRuntime, printer: Printer) {
  return request(runtime, { printer, path: "", method: "DELETE", decode: removedOutcome });
}

export function controlPrinter(runtime: BrowserRuntime, printer: Printer, which: Control) {
  return control(runtime, printer, { control: which }, controlOutcome);
}

function cameraLightBinding(printer: Printer) {
  const { protocol } = printer.model;
  return protocol === "bambu" ? printer.connection_revision && `bambu:${printer.connection_revision}` : protocol;
}

type CameraLight = "light_on" | "light_off";

export function controlCameraLight(
  runtime: BrowserRuntime,
  printer: Printer,
  which: CameraLight,
  keepalive: boolean,
  current: () => Printer | undefined,
) {
  const bound = cameraLightBinding(printer);
  const session = runtime.session;
  function stillCurrent() {
    const next = current();
    return (
      !!bound &&
      !!next &&
      session === runtime.session &&
      cameraLightBinding(next) === bound &&
      availableControls(next).automatic
    );
  }
  return stillCurrent()
    ? control(runtime, printer, { control: which }, controlOutcome, { keepalive, stillCurrent })
    : Promise.resolve(null);
}

export function setTemperature(runtime: BrowserRuntime, printer: Printer, heater: string, target: number) {
  return control(runtime, printer, { control: "set_temperature", heater, target }, temperatureOutcome);
}

export function setFan(runtime: BrowserRuntime, printer: Printer, fan: string, percent: number) {
  return control(runtime, printer, { control: "set_fan", fan, percent }, fanOutcome);
}

export function setAirDuct(runtime: BrowserRuntime, printer: Printer, mode: number) {
  return control(runtime, printer, { control: "set_air_duct", mode }, airDuctOutcome);
}

/** The job's end time prevents a delayed request from clearing a different print. */
export function clearPlate(runtime: BrowserRuntime, printer: Printer) {
  return request(runtime, {
    printer,
    path: "/plate-cleared",
    method: "POST",
    body: { ended_at: printer.job_ended_at ?? null },
    decode: controlOutcome,
  });
}

export type Axis = "x" | "y" | "z" | "e";

export function jog(runtime: BrowserRuntime, printer: Printer, axis: Axis, distance: number) {
  return control(runtime, printer, { control: "jog", axis, distance }, jogOutcome);
}

export function home(runtime: BrowserRuntime, printer: Printer) {
  return control(runtime, printer, { control: "home" }, jogOutcome);
}
