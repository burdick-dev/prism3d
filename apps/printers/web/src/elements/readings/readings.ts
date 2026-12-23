import { runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing } from "lit";
import { guard } from "lit/directives/guard.js";
import { keyed } from "lit/directives/keyed.js";
import { repeat } from "lit/directives/repeat.js";
import { styleMap } from "lit/directives/style-map.js";
import { setAirDuct, setFan, setTemperature } from "../../fleet-data/commands";
import type { Nozzle } from "../../fleet-data/details";
import type { PersonalPrinter } from "../../fleet-data/fleet-printer";
import { bambuControls, idle, type Printer, reach } from "../../fleet-data/printers";
import type { PrusaLink } from "../../fleet-data/prusa-links";
import { notices, type Outcome } from "../../fleet-data/requests";
import "./duct";
import {
  type Command,
  ductView,
  fanTile,
  localTemperatures,
  personalTemperatures,
  type TileView,
  u1NozzleSizes,
} from "./models";
import "./nozzle-tile";
import "./tile";
import "./readings.css";

class PrintersReadings extends LitElement {
  static override properties = {
    printer: { attribute: false },
    link: { attribute: false },
    personal: { attribute: false },
    canControl: { attribute: "can-control", type: Boolean },
    canEdit: { attribute: "can-edit", type: Boolean },
  };

  declare printer: Printer | undefined;
  declare link: PrusaLink | undefined;
  declare personal: PersonalPrinter | undefined;
  declare canControl: boolean;
  declare canEdit: boolean;

  constructor() {
    super();
    this.canControl = false;
    this.canEdit = false;
  }

  protected override createRenderRoot() {
    return this;
  }

  protected override render() {
    const { personal, link } = this;
    const printer = link?.local ?? this.printer;
    if (personal)
      return keyed(
        JSON.stringify([personal.id, "personal", printer?.connection_revision]),
        this.temperatures(personalTemperatures(personal, link), !link || link.fresh),
      );
    if (!printer) return nothing;
    return keyed(JSON.stringify([printer.id, printer.connection_revision]), this.local(printer));
  }

  private local(printer: Printer) {
    const temperatures = this.temperatures(localTemperatures(printer, this.link, this));
    if (reach(printer) === "offline") return html`${temperatures}`;
    const nozzles = printer.details?.nozzles ?? [];
    const sizes = u1NozzleSizes(printer);
    const fans = printer.details?.fans.map((fan) => fanTile(printer, fan, this)) ?? [];
    const duct = ductView(printer, this);
    return html`
      ${temperatures}
      ${guard([JSON.stringify(nozzles)], () => tools(nozzles))}
      ${guard([JSON.stringify(sizes)], () => u1Nozzles(sizes))}
      ${guard([JSON.stringify(fans), JSON.stringify(duct)], () =>
        fans.length || duct
          ? html`
        <section class="printers-readings-section" aria-label="Fans">
          <h3 class="printers-readings-section-title">Fans</h3>
          <div class="printers-readings-grid fans">${this.tiles(fans)}</div>
          ${duct ? html`<printers-reading-duct .variant=${"options"} .configuration=${duct} .run=${this.run}></printers-reading-duct>` : nothing}
        </section>`
          : nothing,
      )}
    `;
  }

  private temperatures(tiles: readonly TileView[], snapshot = false) {
    return guard([JSON.stringify(tiles), snapshot], () =>
      tiles.length
        ? html`
      <section class="printers-readings-section" aria-label="Temperatures">
        <h3 class="printers-readings-section-title">Temperatures</h3>
        <div class="printers-readings-grid" style=${styleMap({ "--tiles": snapshot ? tiles.length : Math.min(4, tiles.length) })}>${this.tiles(tiles)}</div>
      </section>`
        : nothing,
    );
  }

  private tiles(tiles: readonly TileView[]) {
    return repeat(
      tiles,
      (tile) => tile.key,
      (tile) =>
        html`<printers-reading-tile class="printers-readings-anchor" .view=${tile} .run=${this.run}></printers-reading-tile>`,
    );
  }

  private run = async (command: Command): Promise<Outcome> => {
    const printer = this.link?.local ?? this.printer;
    if (
      !this.canControl ||
      !printer ||
      this.personal ||
      reach(printer) === "offline" ||
      bambuControls(printer) === "monitoring_only"
    ) {
      return { ok: false, notice: notices.monitoringOnly };
    }
    const runtime = runtimeFor(this.ownerDocument);
    switch (command.kind) {
      case "heater":
        return idle(printer)
          ? setTemperature(runtime, printer, command.id, command.target)
          : { ok: false, notice: notices.idleOnly };
      case "fan":
        return setFan(runtime, printer, command.id, command.target);
      case "duct":
        return idle(printer)
          ? setAirDuct(runtime, printer, command.mode)
          : { ok: false, notice: notices.airDuctIdleOnly };
      default: {
        const unhandled: never = command;
        return unhandled;
      }
    }
  };
}

function tools(nozzles: readonly Nozzle[]) {
  if (nozzles.length < 2) return nothing;
  return html`<section class="printers-readings-section" aria-label="Toolheads">
    <h3 class="printers-readings-section-title">Toolheads</h3>
    <ul class="printers-readings-nozzles">${repeat(
      nozzles,
      ({ label }) => label,
      (nozzle) => html`
      <li aria-current=${nozzle.active ? "true" : nothing}>
        <printers-reading-nozzle class="printers-readings-nozzle-anchor" .view=${nozzle}></printers-reading-nozzle>
      </li>`,
    )}</ul>
  </section>`;
}

function u1Nozzles(sizes: ReturnType<typeof u1NozzleSizes>) {
  if (!sizes.length) return nothing;
  return html`<section class="printers-readings-section" aria-label="Nozzles">
    <h3 class="printers-readings-section-title">Nozzles</h3>
    <ul class="printers-readings-u1-nozzles" aria-label="Nozzle diameters">${sizes.map(
      ({ label, size }) => html`
      <li class="printers-readings-u1-size">
        <span class="printers-readings-u1-label">${label}</span>
        ${size ? html`<strong class="printers-readings-u1-value">${size}</strong>` : html`<span class="printers-readings-u1-label">not reported</span>`}
      </li>`,
    )}</ul>
  </section>`;
}

export { PrintersReadings as element };
