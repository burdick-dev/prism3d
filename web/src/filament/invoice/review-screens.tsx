import type { ReactNode } from "react";
import type { InvoiceColor, InvoiceLine, InvoiceReview } from "../data/invoice";
import { ChooseColor } from "./color-screen";
import { CheckQuantities, HowManySpools } from "./count-screens";
import { colorAt, type Edit, type Edits, type Screen } from "./edits";
import { ChangeKind, ChooseFilament, type LineScreenProps } from "./line-screens";

/** Each screen's page title. */
export const titles: Record<Screen["kind"], string> = {
  match: "Choose filament",
  counts: "Check quantities",
  "line-kind": "Change line kind",
  "bundle-count": "How many spools?",
  color: "Choose a color",
};

export type ScreenContext = {
  review: InvoiceReview;
  /** The review's lines with the changes so far. */
  lines: InvoiceLine[];
  edits: Edits;
  /** Applies `edit` to the line and goes back to the review. */
  change: (at: number, edit: Edit) => void;
  /** Saves a bundle's count and goes back to the review. */
  count: (at: number, pack: number | null) => void;
  close: () => void;
};

/** A screen's context once its line is known to be in the review. */
type LineContext = ScreenContext & Pick<LineScreenProps, "line" | "original">;

const lineProps = (at: number, context: LineContext): LineScreenProps => ({
  at,
  line: context.line,
  original: context.original,
  currency: context.review.order.currency,
  onApply: (edit) => context.change(at, edit),
  onClose: context.close,
});

function chooseColor(at: number, spot: number, context: LineContext) {
  const edit = context.edits[at];
  const onColor = (color: InvoiceColor | null) => context.change(at, { colors: { ...edit?.colors, [spot]: color } });
  return (
    <ChooseColor
      spot={spot}
      line={context.line}
      current={colorAt(edit, spot)}
      currency={context.review.order.currency}
      onColor={onColor}
      onClose={context.close}
    />
  );
}

type Views = { [K in Screen["kind"]]: (screen: Extract<Screen, { kind: K }>, context: LineContext) => ReactNode };

const views: Views = {
  match: ({ at }, context) => <ChooseFilament {...lineProps(at, context)} />,
  counts: ({ at }, context) => <CheckQuantities {...lineProps(at, context)} lines={context.lines} />,
  "line-kind": ({ at }, context) => <ChangeKind {...lineProps(at, context)} />,
  "bundle-count": ({ at }, context) => (
    <HowManySpools {...lineProps(at, context)} onCount={(pack) => context.count(at, pack)} />
  ),
  color: ({ at, spot }, context) => chooseColor(at, spot, context),
};

/** The screen the review opened, in its place. */
export function ScreenView({ screen, context }: { screen: Screen; context: ScreenContext }) {
  const line = context.lines[screen.at];
  const original = context.review.lines[screen.at];
  if (!line || !original) return null;
  const view = views[screen.kind] as (screen: Screen, context: LineContext) => ReactNode;
  return view(screen, { ...context, line, original });
}
