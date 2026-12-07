import type { PrinterModel } from "./printers";

/**
 * The kinds of printer a person chooses first when adding one, and what each needs to be
 * reached. A type is offered only once the service lists models that speak its protocol.
 */
export type PrinterType = {
  protocol: string;
  name: string;
  description: string;
  namePlaceholder: string;
  address: { placeholder: string; hint: string };
  key: { label: string; required: boolean; hint: string };
};

export const printerTypes: PrinterType[] = [
  {
    protocol: "moonraker",
    name: "Klipper / Moonraker",
    description: "Snapmaker U1, Mainsail, Fluidd, and other Klipper printers",
    namePlaceholder: "e.g. U1",
    address: { placeholder: "192.168.1.42:7125", hint: "Moonraker's address; port 7125 is assumed when left out." },
    key: { label: "API key (optional)", required: false, hint: "Only when Moonraker authorization is turned on." },
  },
  {
    protocol: "prusalink",
    name: "Prusa",
    description: "CORE One, MK4S, MINI+, XL · PrusaLink",
    namePlaceholder: "e.g. Core One L",
    address: { placeholder: "core-one.local", hint: "The printer's PrusaLink address." },
    key: { label: "API key", required: true, hint: "The PrusaLink API key shown in the printer's network settings." },
  },
];

/** The types a person can choose from, in order, given the models the service lists. */
export function availableTypes(models: PrinterModel[]) {
  return printerTypes.filter((type) => models.some((model) => model.protocol === type.protocol));
}

export function typeOf(protocol: string) {
  return printerTypes.find((type) => type.protocol === protocol);
}
