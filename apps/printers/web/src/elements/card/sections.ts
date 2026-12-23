import { nothing } from "lit";
import { guard } from "lit/directives/guard.js";
import { keyed } from "lit/directives/keyed.js";
import type { FleetPrinter, PersonalPrinter } from "../../fleet-data/fleet-printer";
import type { Printer } from "../../fleet-data/printers";
import { type PrusaLink, snapshotSource } from "../../fleet-data/prusa-links";
import { publication } from "../../fleet-data/publication";

function controlValues(printer: Printer) {
  return [
    printer.id, printer.name, printer.address, printer.model.protocol, printer.status, printer.job_state, printer.job_started_at,
    printer.job_name, printer.plate_cleared, printer.connection_revision, printer.developer_mode, printer.bambu_controls,
    printer.light_on, printer.details?.motion,
  ];
}

/** Forward a new record only when this section's command or displayed inputs changed. */
export function cardControls(host: HTMLElement, printer: Printer, operable: boolean) {
  return guard([...controlValues(printer), operable], () =>
    publication(host, "printers-controls", { properties: { printer, operable } }),
  );
}

export function cardFilament(host: HTMLElement, printer: Printer, manual: boolean, canEdit: boolean) {
  return guard([
    printer.id, printer.slots, printer.details?.units, printer.errors, printer.model.protocol, printer.developer_mode,
    printer.bambu_controls, printer.connection_revision, manual, canEdit,
  ], () => publication(host, "printers-filament", {
    attributes: { "printer-id": printer.id, "manual-only": manual },
    properties: { printer, canEdit },
  }));
}

export function cardReadings(
  host: HTMLElement, row: FleetPrinter, printer: Printer | undefined, link: PrusaLink | undefined, canEdit: boolean, canControl: boolean,
) {
  return publication(host, "printers-readings", {
    properties: { printer, link, personal: "snapshot" in row ? row : undefined, canEdit, canControl },
  });
}

export function prusaSnapshot(host: HTMLElement, row: FleetPrinter, link: PrusaLink | undefined) {
  const snapshot = snapshotSource(row, link ? new Map([[row.id, link]]) : undefined);
  return snapshot ? keyed(`${snapshot.account_id}:${snapshot.id}:${snapshot.revision}`,
    publication(host, "printers-prusa", { properties: { snapshot, mode: "snapshot" } }),
  ) : nothing;
}

export function prusaDetails(host: HTMLElement, printer: PersonalPrinter, link: PrusaLink | undefined, detailsVisible: boolean) {
  return publication(host, "printers-prusa", { properties: { printer, snapshot: printer.snapshot, mode: "details", link, detailsVisible } });
}
