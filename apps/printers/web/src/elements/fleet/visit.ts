import type { CameraCardMode } from "../../fleet-data/camera-fleet";
import { initialFleetView } from "../../fleet-data/fleet";
import type { FleetLayout } from "../../settings/preferences";

type CardLayout = Exclude<FleetLayout, "cameras">;

/** The operator's view for this visit; none of these choices are saved preferences. */
export class FleetVisit {
  filters = initialFleetView;
  layout: FleetLayout | undefined;
  readonly expanded: Record<CardLayout, Set<string>> = { cards: new Set(), compact: new Set() };
  readonly open = new Set<string>();
  readonly played = new Set<string>();
  readonly muted = new Set<string>();
  readonly modes = new Map<string, CameraCardMode>();
  floating: { id: string; layout: FleetLayout } | undefined;

  restored() {
    const next = new FleetVisit();
    next.filters = this.filters;
    return next;
  }

  details(id: string, layout: CardLayout) {
    return this.expanded[layout].has(id) !== (layout === "cards");
  }

  toggleDetails(id: string, layout: CardLayout) {
    toggle(this.expanded[layout], id);
  }

  mode(id: string) {
    return this.modes.get(id) ?? "tile";
  }

  hidden = (id: string) => this.mode(id) === "row" || (this.mode(id) === "card" && this.muted.has(id));
  hasPlayed = (id: string) => this.played.has(id);
}

export function toggle(set: Set<string>, id: string) {
  if (set.delete(id)) return false;
  set.add(id);
  return true;
}
