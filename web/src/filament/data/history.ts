// How a spool's history reads on its page (#123 step 5.3, Figma History card). Nothing here
// renders.

import { day, grams, money } from "./format";
import type { SpoolEvent } from "./spools";

export type HistoryLine = { title: string; detail: string };

const reasons: Record<string, string> = { given_away: "given away", damaged: "damaged", other: "other reason" };

const fields: Record<string, string> = {
  starting_grams: "starting weight",
  empty_spool_grams: "empty spool",
  bought_on: "bought",
  seller: "seller",
  price: "price",
  lot: "lot",
  notes: "notes",
};

const number = (value: unknown) => Number(value ?? 0);

const text = (value: unknown) => (typeof value === "string" && value ? value : null);

type Holder = { name: string | null; grams: unknown } | null;

/** "1000 g spool · $24.99 from Polymaker". */
function bought(detail: Record<string, unknown>): string {
  const kind = { spool: "spool", cardboard: "cardboard spool", refill: "refill" }[String(detail.bought_as)] ?? "";
  const parts = [`${grams(number(detail.grams))} ${kind}`.trim()];
  const price = text(String(detail.price ?? ""));
  const currency = text(detail.currency);
  const seller = text(detail.seller);
  if (price && currency) parts.push(`${money(Number(price), currency)}${seller ? ` from ${seller}` : ""}`);
  else if (seller) parts.push(`from ${seller}`);
  return parts.join(" · ");
}

const released = (detail: Record<string, unknown>) => (number(detail.tags_released) > 0 ? ["tags released"] : []);

const holderName = (holder: Holder) => (holder?.name ? holder.name : "its own spool");

/** One change as the History card reads it. */
export function historyLine(event: SpoolEvent): HistoryLine {
  const when = day(event.at);
  const detail = event.detail;
  const line = (title: string, ...more: string[]) => ({ title, detail: [when, ...more].join(" · ") });
  switch (event.kind) {
    case "added":
      return line("Added from the catalog", bought(detail));
    case "edited":
      return line(
        "Details edited",
        Object.keys(detail)
          .map((field) => fields[field] ?? field)
          .join(", "),
      );
    case "weighed":
      return line(`Weight ${number(detail.from)} → ${grams(number(detail.to))}`);
    case "holder": {
      const from = detail.from as Holder;
      const to = detail.to as Holder;
      const title = from ? `Moved from ${holderName(from)} to ${holderName(to)}` : `Put on ${holderName(to)}`;
      return line(title, `${grams(number(to?.grams))} empty`);
    }
    case "used_up":
      return line(
        "Used up and archived",
        detail.cause === "weighed" ? "weight reached 0 g" : "marked as used up",
        ...released(detail),
      );
    case "archived":
      return line(
        `Archived: ${reasons[String(detail.reason)] ?? "other reason"}`,
        `${grams(number(detail.grams))} left`,
        ...released(detail),
      );
    case "restored":
      return line("Not used up after all", `${grams(number(detail.grams))} left`);
    case "moved":
      return line(`Moved ${text(detail.from) ?? "not placed"} → ${text(detail.to) ?? "not placed"}`);
    case "tag_added":
      return line("NFC tag added", text(detail.value) ?? "");
    case "tag_removed":
      return line("NFC tag removed", text(detail.value) ?? "");
  }
}

/** The history newest first, as the card lists it. */
export const historyLines = (history: SpoolEvent[]) => [...history].reverse().map(historyLine);
