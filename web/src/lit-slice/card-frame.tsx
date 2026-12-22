import { createElement, type ReactNode, useCallback, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { CardSpoolPlacement } from "./spool";

type CardProps = {
  name: string;
  model: string;
  state: string;
  machine: ReactNode;
  tools: ReactNode;
  summary: ReactNode;
  details: ReactNode;
  actions: ReactNode;
  readingsId: string;
  expanded: boolean;
};

function port(tag: "div" | "span", className?: string) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  return node;
}

function cardParts() {
  const summary = port("div", "printers-react-port");
  const actions = port("div", "printers-react-port");
  return { machine: port("span", "well"), tools: port("div", "card-tools"), summary, details: port("div"), actions };
}

type CardElement = HTMLElement & {
  setCardParts(parts: ReturnType<typeof cardParts>): void;
  placeSpool(): Promise<HTMLElement>;
};

/** #558: the published card owns its frame; undisplaced React sections keep their content and state. */
export function CardFrame({ name, model, state, readingsId, expanded, ...sections }: CardProps) {
  const card = useRef<CardElement>(null);
  const placeSpool = useCallback(
    () => card.current?.placeSpool() ?? Promise.reject(new Error("The printer card is not mounted")),
    [],
  );
  const [parts] = useState(cardParts);
  const { details } = parts;
  useLayoutEffect(() => {
    details.id = readingsId;
    details.hidden = !expanded;
  }, [details, expanded, readingsId]);
  useLayoutEffect(() => {
    const element = card.current;
    // Portals have committed; expose the connected frame to the old layout in this paint.
    element?.setCardParts(parts);
  }, [parts]);

  return createElement(
    "printers-card",
    { ref: card, "printer-name": name, "model-name": model, state },
    createPortal(sections.machine, parts.machine),
    createPortal(sections.tools, parts.tools),
    createPortal(sections.summary, parts.summary),
    createPortal(
      <CardSpoolPlacement value={placeSpool}>{expanded ? sections.details : null}</CardSpoolPlacement>,
      parts.details,
    ),
    createPortal(sections.actions, parts.actions),
  );
}
