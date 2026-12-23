import "../drying/drying-history";
import { html, type LitElement, nothing } from "lit";
import { colorText, type Suggestion } from "../data/linking";
import { navigate } from "../data/location";
import { returnSpool } from "../data/places";
import { mySpoolsAddress } from "../data/remembered-search";
import { linkRfidTag, tagOfSlot, type UnlinkedSlot } from "../data/rfid-tags";
import type { Spool } from "../data/spools";
import { capabilities } from "../host";
import { focusLabelCard, labelCard } from "../label-card";
import { Menu } from "../menu";
import { NarrowViewport } from "../ui";
import { chooseDialog, choosesOnArrival, matchedBanner, unchosenBanner } from "./choose-filament";
import { editDetailsDialog } from "./edit-details";
import { purchaseDialog } from "./edit-purchase";
import { type HeaderActions, meta, moreItems, title } from "./header";
import { linkDialog } from "./link-dialog";
import { linkRfidTagDialog } from "./link-rfid-tag";
import { linkSearch } from "./link-search";
import { spoolId } from "./markup";
import { moveDialog } from "./move";
import { nowInCatalog } from "./now-in-catalog";
import { locationCard, purchaseCard } from "./purchase";
import { putOnDialog } from "./put-on";
import { recentPrints } from "./recent-prints";
import { spoolDatasheet } from "./spool-datasheet";
import { archivedSpool, onOrder } from "./status";
import { addTagDialog, tagsCard } from "./tags";
import { Task } from "./task";
import { weightCard } from "./weight";

type Open =
  | { dialog: "purchase" | "filament" | "holder" | "move" | "tag" | "rfid" | "choose" }
  | { dialog: "link"; suggestion: Suggestion | null };

/** Transient editor state and templates for the published detail element. */
export class SpoolContent {
  private readonly viewport: NarrowViewport;
  private readonly menu: Menu;
  private readonly move: Task;
  private readonly scale = spoolId();
  private open: Open | null = null;
  private matched = false;
  private currentSearch: string | undefined;

  constructor(private readonly host: LitElement) {
    this.viewport = new NarrowViewport(host);
    this.menu = new Menu(host);
    this.move = new Task(host);
  }

  reset() {
    this.open = null;
    this.matched = false;
    this.currentSearch = undefined;
    this.move.reset();
    this.menu.hostDisconnected();
    if (this.host.isConnected) this.menu.hostConnected();
  }

  arrival(spool: Spool, editable: boolean, search: string) {
    if (search === this.currentSearch) return;
    this.currentSearch = search;
    if (editable && spool.to_choose && !spool.removed_at && choosesOnArrival(search)) this.open = { dialog: "choose" };
  }

  render(spool: Spool, editable: boolean, suggestion: Suggestion | null) {
    const actions = this.actions(suggestion);
    const narrow = this.viewport.value;
    const menu = this.menu.render("More ▾", "pill secondary filament-spool-detail-pill", moreItems(spool, actions));
    return html`
      ${title(spool, narrow, this.move.busy, editable, actions, menu)}
      ${editable ? this.banners(spool, suggestion, actions.catalog) : nothing}
      <div class="spool-columns filament-spool-detail-columns">
        <div class="spool-main filament-spool-detail-main">
          ${spool.on_order ? nothing : weightCard(spool, narrow, editable, this.scale, actions.holder)}
          ${recentPrints(spool, narrow)}
          ${spoolDatasheet(spool)}
        </div>
        <div class="spool-side filament-spool-detail-side">
          ${this.side(spool, editable, narrow, actions)}
          ${labelCard({ spool: spool.code }, spool.history.length)}
        </div>
      </div>
      ${editable ? this.dialog(spool) : nothing}`;
  }

  private actions(suggestion: Suggestion | null): HeaderActions {
    return {
      purchase: () => this.show({ dialog: "purchase" }),
      filament: () => this.show({ dialog: "filament" }),
      catalog: () => this.show({ dialog: "link", suggestion }),
      holder: () => this.show({ dialog: "holder" }),
      move: () => this.show({ dialog: "move" }),
      weigh: () => this.focusScale(),
      print: () => focusLabelCard(this.host),
    };
  }

  private side(spool: Spool, editable: boolean, narrow: boolean, actions: HeaderActions) {
    const purchase = editable ? purchaseCard(spool, actions.purchase) : nothing;
    if (spool.on_order) return purchase;
    return html`
      ${locationCard(spool, capabilities().printers, editable, this.move, actions.move, () => this.goHome(spool.code))}
      ${purchase}
      ${
        editable
          ? tagsCard(
              spool,
              narrow,
              () => this.show({ dialog: "tag" }),
              () => this.show({ dialog: "rfid" }),
            )
          : nothing
      }
      <filament-drying-history .code=${spool.code} .narrow=${narrow}></filament-drying-history>`;
  }

  private banners(spool: Spool, suggestion: Suggestion | null, review: () => void) {
    return html`${
      suggestion
        ? nowInCatalog({
            title: `Now in the catalog: ${colorText(suggestion)}`,
            detail: "Linking shows each value that differs, so you choose which to keep.",
            onReview: review,
          })
        : nothing
    }
      ${
        spool.to_choose && !spool.removed_at
          ? unchosenBanner(() => this.show({ dialog: "choose" }))
          : this.matched
            ? matchedBanner(spool)
            : nothing
      }
      ${archivedSpool(spool)}${onOrder(spool)}`;
  }

  private dialog(spool: Spool): unknown {
    const { close, open } = this;
    if (!open) return nothing;
    switch (open.dialog) {
      case "purchase":
        return purchaseDialog(spool, meta(spool, false), close, () => navigate(mySpoolsAddress()));
      case "filament":
        return editDetailsDialog(spool, close);
      case "holder":
        return putOnDialog(spool, close);
      case "move":
        return moveDialog(spool, close, this.clearMove);
      case "tag":
        return addTagDialog(spool.code, close);
      case "rfid":
        return linkRfidTagDialog({ onLink: (slot) => linkTag(spool.code, slot), onLinked: close, onClose: close });
      case "choose":
        return chooseDialog(spool, this.chose, close);
      case "link":
        return open.suggestion
          ? linkDialog({ suggestion: open.suggestion, onLinked: () => {}, onClose: close })
          : linkSearch(spool, (suggestion) => this.show({ dialog: "link", suggestion }), close);
      default: {
        const unreachable: never = open;
        return unreachable;
      }
    }
  }

  private show(open: Open) {
    this.open = open;
    this.host.requestUpdate();
  }

  private readonly close = () => {
    this.open = null;
    this.host.requestUpdate();
  };
  private readonly chose = () => {
    this.matched = true;
    this.close();
  };
  private readonly clearMove = () => {
    this.move.reset();
    this.host.requestUpdate();
  };
  private goHome(code: string) {
    void this.move.run(
      () => returnSpool(code),
      () => {},
    );
  }

  private focusScale() {
    const field = this.host.ownerDocument.getElementById(this.scale);
    field?.scrollIntoView({ block: "center" });
    field?.focus();
  }
}

async function linkTag(code: string, slot: UnlinkedSlot) {
  const linked = await linkRfidTag(code, tagOfSlot(slot));
  return linked.ok ? null : linked.error;
}
