import { type BrowserRuntime, type Resource, ResourceController } from "@prism3d/shared/runtime";
import type { LitElement } from "lit";
import { getFilament } from "../data/catalog";
import { getPrinterSlot, slotOnly } from "../data/printer-slot";
import { keys, readValue, resource } from "../data/query";
import { getUntaggedSpools, tagOfParams } from "../data/rfid-tags";
import { getSpoolValues } from "../data/spool-details";
import { getShelf, type Spool } from "../data/spools";
import { spoolResource } from "../spool-resource";
import { BLANK, formOf, likeForm, type Start, valuesOfFilament } from "./custom-form";
import { chosenColor } from "./slot";

type Source = { kind: "choose" | "slot" | "catalog" | "like" | "custom"; params: URLSearchParams };

export function sourceOf(search: string, printers: boolean): Source {
  const params = new URLSearchParams(search);
  if (!params.size) return { kind: "choose", params };
  if (printers && params.has("printer")) return { kind: "slot", params };
  if (params.has("custom")) return { kind: "custom", params };
  if (params.has("like")) return { kind: "like", params };
  return { kind: printers || params.has("filament") ? "catalog" : "choose", params };
}

export function startOf(source: Source): Start {
  const code = source.params.get("like")?.trim().toUpperCase();
  return code ? { kind: "spool", code } : { kind: "filament", id: source.params.get("filament") ?? "" };
}

/** Bind only on identifier changes; a refresh must not reset an open draft. */
class Read<T> {
  readonly controller: ResourceController<T>;
  private key: string | null = null;

  constructor(host: LitElement) {
    this.controller = new ResourceController(host);
  }

  use(runtime: BrowserRuntime, key: string | null, definition: (id: string) => Resource<T>) {
    if (this.key === key) return;
    this.key = key;
    this.controller.use(key === null ? undefined : runtime, key === null ? undefined : definition(key));
  }

  get data() {
    const value = this.controller.value;
    return readValue(value?.status === "ready" && value.refreshing ? undefined : value);
  }

  get missing() {
    const value = this.controller.value;
    return value?.status === "ready" && value.data === null;
  }
}

const definitions = {
  filament: (id: string) => resource([...keys.catalog, "filament", id], (context) => getFilament(id, context)),
  slot: (search: string) =>
    resource(keys.printerSlot(search), (context) => getPrinterSlot(new URLSearchParams(search), context), {
      staleTime: 0,
      reportRefreshing: true,
    }),
  spool: spoolResource,
  values: (code: string) => resource(keys.spoolDetails(code), (context) => getSpoolValues(code, context)),
  untagged: () => resource(keys.untaggedSpools, getUntaggedSpools),
  shelf: () => resource(keys.shelf, getShelf),
};

export class AddReads {
  readonly filament;
  readonly slot;
  readonly spool;
  readonly values;
  readonly untagged;
  readonly shelf;

  constructor(host: LitElement) {
    this.filament = new Read<Awaited<ReturnType<typeof getFilament>>>(host);
    this.slot = new Read<Awaited<ReturnType<typeof getPrinterSlot>>>(host);
    this.spool = new Read<Spool | null>(host);
    this.values = new Read<Awaited<ReturnType<typeof getSpoolValues>>>(host);
    this.untagged = new Read<Awaited<ReturnType<typeof getUntaggedSpools>>>(host);
    this.shelf = new Read<Awaited<ReturnType<typeof getShelf>>>(host);
  }

  update(runtime: BrowserRuntime, source: Source, start: Start) {
    const { kind, params } = source;
    const code = kind === "like" || (kind === "custom" && start.kind === "spool") ? startOfSpool(start) : null;
    this.spool.use(runtime, code, definitions.spool);
    this.values.use(runtime, code, definitions.values);
    this.shelf.use(runtime, kind === "custom" && start.kind === "spool" ? "shelf" : null, definitions.shelf);
    this.slot.use(runtime, kind === "slot" ? slotOnly(params) : null, definitions.slot);
    const id = this.filamentId(source, start);
    this.filament.use(runtime, id ?? null, definitions.filament);
    this.untagged.use(runtime, kind === "slot" && tagOfParams(params) ? "untagged" : null, definitions.untagged);
  }

  private filamentId({ kind, params }: Source, start: Start) {
    if (kind === "catalog") return params.get("filament");
    if (kind === "custom") return start.kind === "filament" && start.id ? start.id : null;
    if (kind === "like") {
      const spool = this.spool.data.value;
      return spool && !spool.custom && spool.color?.id ? spool.filament?.id : null;
    }
    if (kind === "slot") {
      const slot = this.slot.data.value;
      return slot && !slot.spool && tagOfParams(params) ? (chosenColor(params) ?? slot.color)?.filament_id : null;
    }
    return null;
  }

  get spoolFailed() {
    return this.spool.missing || this.values.data.value?.ok === false;
  }

  customStart(start: Start, like: string | null) {
    if (start.kind === "blank") return { values: BLANK, form: formOf(BLANK, null), source: "the catalog" };
    if (start.kind === "filament") {
      const filament = this.filament.data.value?.filament;
      if (!filament) return null;
      const values = valuesOfFilament(filament);
      return { values, form: formOf(values, null), source: `${values.brand} ${values.filament.name}` };
    }
    const spool = this.spool.data.value;
    const loaded = this.values.data.value;
    if (!spool || !loaded?.ok) return null;
    const { values } = loaded.value;
    const form = start.code === like ? likeForm(loaded.value, spool) : formOf(values, spool);
    return { values, form, source: `spool ${spool.code}` };
  }
}

function startOfSpool(start: Start) {
  return start.kind === "spool" && start.code ? start.code : null;
}

export type AddSource = ReturnType<typeof sourceOf>;
