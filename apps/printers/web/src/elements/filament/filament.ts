import { type BrowserRuntime, ResourceController, runtimeFor } from "@prism3d/shared/runtime";
import { html, LitElement, nothing, type TemplateResult } from "lit";
import { keyed } from "lit/directives/keyed.js";
import { bambuControls, type Printer, reach, type Slot } from "../../fleet-data/printers";
import { printersResource } from "../../fleet-data/resources";
import { AssignmentDialog } from "./assign-dialog";
import { heldAnswer, type SlotRead, slotDetails } from "./slot-details";
import { SlotPopover } from "./slot-popover";
import { SlotReads } from "./slot-reads";
import { allTiles, filamentLayout, type Tile } from "./slots";
import { filamentView, slotButton } from "./tiles-view";
import "./filament.css";
import "./details.css";
import "./assign-dialog.css";

let nextId = 0;

class PrintersFilament extends LitElement {
  static override properties = {
    printerId: { attribute: "printer-id" },
    printer: { attribute: false },
    manualOnly: { type: Boolean, attribute: "manual-only" },
    canEdit: { type: Boolean, attribute: "can-edit" },
    runtime: { attribute: false },
  };

  declare printerId: string | undefined;
  /** The enclosing card may provide the same fleet record it is already showing. */
  declare printer: Printer | undefined;
  /** A linked Prusa Connect card shows inventory, not the local sensor reports. */
  declare manualOnly: boolean;
  /** Whether the enclosing card can offer Open Edit printer in a monitoring notice. */
  declare canEdit: boolean;
  declare runtime: BrowserRuntime | undefined;
  private readonly printers = new ResourceController<Printer[]>(this);
  private readonly inventory = new SlotReads(this);
  private readonly ids = new Map<string, string>();
  private readonly slotPopover = new SlotPopover(this, (id) => this.ids.get(id));
  private readonly assignment = new AssignmentDialog(this, (id) => this.slotPopover.restore(id));
  private readonly dialogId = `printers-filament-assign-${++nextId}`;
  private layout: ReturnType<typeof filamentLayout> = { kind: "none" };

  protected override createRenderRoot() {
    return this;
  }

  protected override willUpdate(changes: ReadonlyMap<PropertyKey, unknown>) {
    if (changes.has("printer") || changes.has("printerId") || changes.has("runtime")) {
      const lookup = this.printerId && !this.printer;
      this.printers.use(lookup ? this.browser : undefined, lookup ? printersResource : undefined);
    }
    const printer = this.current;
    this.layout =
      printer && (this.manualOnly || reach(printer) !== "offline")
        ? filamentLayout(printer, this.manualOnly)
        : { kind: "none" };
    this.syncTiles(allTiles(this.layout));
  }

  private syncTiles(tiles: readonly Tile[]) {
    if (!this.hasDetails(tiles, this.slotPopover.id)) this.slotPopover.close();
    for (const id of this.ids.keys()) {
      if (!tiles.some((tile) => tile.id === id)) this.ids.delete(id);
    }
    const editing = this.hasDetails(tiles, this.assignment.tileId) && this.writable;
    this.assignment.checkAccess(editing ? this.browser : undefined);
    const resources = tiles.flatMap((tile) =>
      tile.inventory &&
      (tile.kind !== "sensor" || tile.id === this.slotPopover.id || tile.id === this.assignment.tileId)
        ? [[tile.id, tile.inventory] as const]
        : [],
    );
    if (this.isConnected) this.inventory.sync(resources.length ? this.browser : undefined, new Map(resources));
  }

  private hasDetails(tiles: readonly Tile[], id: string | undefined) {
    const tile = tiles.find((tile) => tile.id === id);
    if (!tile) return false;
    if (tile.kind === "holder" || tile.kind === "assumed-holder") return heldAnswer(this.read(tile)) !== undefined;
    return tile.kind === "sensor" && tile.slot.loaded;
  }

  protected override render() {
    return html`${keyed(
      this.current?.id,
      filamentView(this.layout, {
        read: (tile) => this.read(tile),
        retry: (tile) => this.inventory.retry(tile.id),
        open: (tile, slot, content) => this.renderSlot(tile, slot, content),
      }),
    )}${this.assignment.render(this.dialogId)}`;
  }

  private get current() {
    const value = this.printers.value;
    const printers = value?.status === "ready" || value?.status === "failed" ? value.data : undefined;
    return this.printer ?? printers?.find(({ id }) => id === this.printerId);
  }

  private get browser() {
    return this.runtime ?? runtimeFor(this.ownerDocument);
  }

  private get monitoring() {
    const printer = this.current;
    return this.manualOnly || (printer !== undefined && bambuControls(printer) === "monitoring_only");
  }

  private get writable() {
    const access = this.browser.session?.access;
    return !this.monitoring && access !== undefined && access.role !== "guest";
  }

  private read(tile: Tile): SlotRead {
    return this.inventory.value(tile.id) ?? { status: "loading" };
  }

  private panelId(tile: Tile) {
    const found = this.ids.get(tile.id);
    if (found) return found;
    const id = `printers-filament-slot-${++nextId}`;
    this.ids.set(tile.id, id);
    return id;
  }

  private renderSlot(tile: Tile, slot: Slot, content: TemplateResult) {
    const id = this.panelId(tile);
    const printer = this.current;
    const details = printer && this.slotPopover.id === tile.id ? this.details(id, tile, slot, printer) : nothing;
    return slotButton(tile, slot, content, {
      id,
      details,
      show: () => {
        if (!this.assignment.tileId) this.slotPopover.open(tile.id);
      },
      leave: () => this.slotPopover.leave(),
    });
  }

  private details(id: string, tile: Tile, slot: Slot, printer: Printer) {
    return slotDetails({
      id,
      tile,
      slot,
      printerId: printer.id,
      runtime: this.browser,
      inventory: this.read(tile),
      retry: () => this.inventory.retry(tile.id),
      monitoring: this.monitoring,
      ...(this.writable
        ? {
            assign: (place) => {
              if (!this.writable) return;
              this.assignment.open({ ...tile, slot }, place, this.browser);
              this.slotPopover.close();
            },
          }
        : {}),
      ...(this.canEdit && !this.manualOnly
        ? {
            edit: () =>
              this.dispatchEvent(
                new CustomEvent("printers-readings-edit", {
                  detail: { printerId: printer.id },
                  bubbles: true,
                  composed: true,
                }),
              ),
          }
        : {}),
    });
  }
}

export { PrintersFilament as element };
