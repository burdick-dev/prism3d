import type { PrinterModel } from "../data/printers";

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
  key: {
    label: string;
    required: boolean;
    hint: string;
    placeholder?: string;
    /** What the edit form says when one is saved; `savedKey` unless the type names it otherwise. */
    saved?: { placeholder: string; hint: string };
  };
  /** What the edit form says a changed connection means; "address or API key" when left out. */
  tested?: string;
  /** Bambu printers are named by their serial number on the printer's broker. */
  serial?: { label: string; placeholder: string; hint: string };
};

export const savedKey = {
  placeholder: "A key is saved",
  hint: "Leave empty to keep the saved key, or enter a new one.",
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
  {
    protocol: "bambu",
    name: "Bambu Lab",
    description: "X1, P, A, H2, and H3 series · LAN Only",
    namePlaceholder: "e.g. X1C",
    address: { placeholder: "192.168.1.60", hint: "The printer's address on your network." },
    serial: {
      label: "Serial number",
      placeholder: "01P00A000000000",
      hint: "On the printer's screen under Settings › Device.",
    },
    key: {
      label: "LAN access code",
      required: true,
      placeholder: "From the printer's network settings",
      hint: "The printer must be in LAN Only mode. Developer Mode is needed for controls.",
      saved: {
        placeholder: "An access code is saved",
        hint: "Leave empty to keep the saved code at this address. If the address changes, enter the code again.",
      },
    },
    tested: "address, serial, or access code",
  },
];

/** The types a person can choose from, in order, given the models the service lists. */
export function availableTypes(models: PrinterModel[]) {
  return printerTypes.filter((type) => models.some((model) => model.protocol === type.protocol));
}

export function typeOf(protocol: string) {
  return printerTypes.find((type) => type.protocol === protocol);
}
