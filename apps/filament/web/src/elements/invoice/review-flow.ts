import { nothing } from "lit";
import type { Filament } from "../../data/catalog";
import type { PlaceCard } from "../../data/places";
import {
  colorAt,
  type Edit,
  type Edits,
  editedLines,
  isBundle,
  spoolsOf,
  totalOf,
  withCount,
} from "../../invoice/edits";
import { purchaseContents } from "../../invoice/purchase";
import type { Review } from "../../invoice/reading";
import { ImportFlow } from "./import-flow";
import type { Screen } from "./lines";
import { changeKind, chooseColor, chooseFilament, filamentColors, type LineScreen } from "./matching";
import { checkQuantities, howManySpools } from "./quantities";
import { reviewLines } from "./review";

type ScreenDraft =
  | Extract<Screen, { kind: "color" }>
  | { kind: "match" | "line-kind"; at: number }
  | { kind: "counts"; at: number; pack: string; quantity: string }
  | { kind: "bundle-count"; at: number; count: string };

const screenTitles: Record<ScreenDraft["kind"], string> = {
  match: "Choose filament",
  counts: "Check quantities",
  "line-kind": "Change line kind",
  "bundle-count": "How many spools?",
  color: "Choose a color",
};

type Data = {
  filament: Filament | null;
  catalogReady: boolean;
  catalogFailed: boolean;
  retryCatalog: () => void;
  places: { places: readonly PlaceCard[]; unread: boolean };
};

export class ReviewFlow {
  private edits: Edits = {};
  private screen: ScreenDraft | null = null;
  private bundle: number;
  private importing: ImportFlow | null = null;

  constructor(
    private readonly source: Review,
    private readonly id: string,
    private readonly update: () => void,
    private readonly isCurrent: () => boolean,
  ) {
    this.bundle = source.review.lines.findIndex(isBundle);
  }

  get filamentId() {
    if (this.screen?.kind !== "match") return undefined;
    const match = this.source.review.lines[this.screen.at]?.match;
    return match?.kind === "matched" ? match.color.filament_id : undefined;
  }

  get needsPlaces() {
    return this.importing?.needsPlaces ?? false;
  }

  dispose() {
    this.importing?.dispose();
  }

  title(data: Data) {
    return this.importing?.title(data.places) ?? (this.screen ? screenTitles[this.screen.kind] : "Review purchase");
  }

  view(data: Data, onAgain: () => void) {
    if (this.importing) return this.importing.view(data.places);
    const { name, review, note } = this.source;
    const lines = editedLines(review, this.edits);
    if (this.screen) return this.editLine(this.screen, lines, data);
    return reviewLines({
      name,
      review,
      note,
      lines,
      edits: this.edits,
      open: this.bundle,
      onAgain,
      onOpen: (at) => {
        this.bundle = at;
        this.update();
      },
      onScreen: (screen) => this.open(screen),
      onImport: () => {
        this.importing = new ImportFlow({
          id: this.id,
          order: { order: review.order, spools: spoolsOf(lines), total: totalOf(lines) },
          contents: purchaseContents(lines, this.edits),
          update: this.update,
          isCurrent: this.isCurrent,
          onBack: () => {
            this.importing = null;
            this.update();
          },
        });
        this.update();
      },
    });
  }

  private open(screen: Screen) {
    const line = editedLines(this.source.review, this.edits)[screen.at];
    if (!line) return;
    if (screen.kind === "counts") {
      this.setScreen({
        kind: screen.kind,
        at: screen.at,
        pack: String(line.pack ?? 1),
        quantity: String(line.quantity),
      });
    } else if (screen.kind === "bundle-count") {
      this.setScreen({ kind: screen.kind, at: screen.at, count: String(line.pack ?? "") });
    } else if (screen.kind === "color") {
      this.setScreen(screen);
    } else {
      this.setScreen({ kind: screen.kind, at: screen.at });
    }
  }

  private setScreen(screen: ScreenDraft | null) {
    this.screen = screen;
    this.update();
  }

  private apply(at: number, edit: Edit) {
    this.edits[at] = { ...this.edits[at], ...edit };
    this.setScreen(null);
  }

  private editLine(screen: ScreenDraft, lines: ReturnType<typeof editedLines>, data: Data) {
    const { at } = screen;
    const { review } = this.source;
    const line = lines[at];
    const original = review.lines[at];
    if (!line || !original) return nothing;
    const props: LineScreen = {
      at,
      line,
      original,
      currency: review.order.currency,
      onApply: (edit) => this.apply(at, edit),
      onClose: () => this.setScreen(null),
    };
    const edit = this.edits[at];
    switch (screen.kind) {
      case "match":
        return chooseFilament(props, {
          colors: data.filament ? filamentColors(data.filament) : data.catalogReady ? [] : null,
          failed: data.catalogFailed,
          retry: data.retryCatalog,
        });
      case "line-kind":
        return changeKind(props);
      case "color":
        return chooseColor({
          ...props,
          spot: screen.spot,
          current: colorAt(edit, screen.spot),
          onColor: (color) => this.apply(at, { colors: { ...edit?.colors, [screen.spot]: color } }),
        });
      case "bundle-count":
        return howManySpools(props, {
          id: this.id,
          value: screen.count,
          onValue: (count) => this.setScreen({ ...screen, count }),
          onCount: (pack) => this.apply(at, withCount(edit, pack, line.quantity)),
        });
      case "counts":
        return checkQuantities(props, {
          id: this.id,
          lines,
          pack: screen.pack,
          quantity: screen.quantity,
          onPack: (pack) => this.setScreen({ ...screen, pack }),
          onQuantity: (quantity) => this.setScreen({ ...screen, quantity }),
        });
      default: {
        const unreachable: never = screen;
        throw new Error(`Unexpected review screen: ${unreachable}`);
      }
    }
  }
}
