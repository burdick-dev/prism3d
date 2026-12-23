import { html, nothing } from "lit";
import type { Printer } from "../../fleet-data/printers";
import { locationMaxLength } from "./local-api";
import { type PrinterType, savedKey } from "./printer-types";
import { button, field } from "./view";

export function identityFields(id: string, printer: Printer | undefined, type: PrinterType | undefined) {
  const serial = type?.serial;
  return html`
    ${field(id, {
      label: "Printer name",
      name: "name",
      required: true,
      initial: printer?.name,
      placeholder: printer ? undefined : (type?.namePlaceholder ?? "e.g. U1"),
    })}
    ${field(id, {
      label: "Location (optional)",
      name: "location",
      initial: printer?.location ?? "",
      maxlength: locationMaxLength,
      placeholder: "e.g. Workshop or Lab",
      hint: "Leave blank for No location.",
    })}
    ${field(id, {
      label: "Address",
      name: "address",
      required: true,
      initial: printer?.address,
      placeholder: printer ? undefined : (type?.address.placeholder ?? "printer.local"),
      hint: type?.address.hint,
    })}
    ${
      serial
        ? field(id, {
            label: serial.label,
            name: "serial",
            required: true,
            initial: printer?.serial ?? "",
            autocomplete: "off",
            placeholder: printer ? undefined : serial.placeholder,
            hint: serial.hint,
          })
        : nothing
    }`;
}

export function keyField(
  id: string,
  printer: Printer | undefined,
  type: PrinterType | undefined,
  forget: boolean,
  change: (forget: boolean) => void,
) {
  const key = type?.key;
  const hasSaved = printer?.has_token && !forget;
  const saved = key?.saved ?? savedKey;
  const prusa = type?.protocol === "prusalink";
  const savedHint = prusa
    ? "Leave empty to keep the key at this address. If the address changes, enter the PrusaLink API key again or forget the saved key."
    : saved.hint;
  return html`${field(id, {
    label: key?.label ?? "API key (optional)",
    name: "token",
    secret: true,
    required: !printer && key?.required,
    placeholder: hasSaved ? saved.placeholder : printer ? undefined : key?.placeholder,
    hint: hasSaved ? savedHint : key?.hint,
  })}
  ${printer?.has_token && (!key?.required || prusa) ? forgetKey(forget, change) : nothing}`;
}

function forgetKey(forget: boolean, change: (forget: boolean) => void) {
  return forget
    ? html`<p class="printers-editor-hint"><input type="hidden" name="forget_token" value="1">
      The saved key will be forgotten when you save. ${button("Keep it", () => change(false), false, "link")}
    </p>`
    : button("Forget the saved key", () => change(true), false, "danger-link");
}
