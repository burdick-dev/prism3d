import type { releaseDocument } from "../../host/web/release-document";
import { elementLoader } from "../../shared/web/src/element-loader";
import type * as Runtime from "../../shared/web/src/runtime";

type Parts = Readonly<{
  machine: HTMLElement;
  tools: HTMLElement;
  summary: HTMLElement;
  details: HTMLElement;
  actions: HTMLElement;
}>;

type Card = HTMLElement & {
  setCardParts(parts: Parts): void;
  placeSpool(): Promise<HTMLElement>;
};

declare global {
  interface Window {
    contractHost: {
      mountSpool(code: string, view?: "weight"): Promise<void>;
      mountCard(printer: { name: string; model: string; state: string }): Promise<void>;
      placeCardSpool(code: string): Promise<string>;
    };
  }
}

function isCard(element: HTMLElement): element is Card {
  return (
    "setCardParts" in element &&
    typeof element.setCardParts === "function" &&
    "placeSpool" in element &&
    typeof element.placeSpool === "function"
  );
}

function part(label: string) {
  const region = document.createElement("section");
  region.setAttribute("aria-label", label);
  return region;
}

function cardParts() {
  const actions = part("Printer actions");
  const button = document.createElement("button");
  button.textContent = "Show printer controls";
  button.addEventListener("click", () => {
    const controls = part("Printer controls");
    controls.textContent = "Controls";
    actions.append(controls);
  });
  actions.append(button);
  return {
    machine: part("Machine badge"),
    tools: part("Printer tools"),
    summary: part("Printer summary"),
    details: part("Printer material"),
    actions,
  };
}

export async function prepareDocument(
  { installRuntime, readAccess, RuntimeError }: typeof Runtime,
  { installed, elements }: ReturnType<typeof releaseDocument>["placements"],
  apiPrefix: string,
  upstream: boolean,
) {
  const main = document.createElement("main");
  document.body.append(main);
  const load = elementLoader();
  const runtime = installRuntime(document, {
    installed,
    ingressPath: apiPrefix,
    placeElement(owner, tag) {
      const publication = elements.find((candidate) => candidate.owner === owner && candidate.tag === tag);
      if (!publication) throw new Error(`Missing publication for ${owner}/${tag}`);
      return load(publication);
    },
  });
  const permission = upstream
    ? await readAccess(apiPrefix, new AbortController().signal)
    : { access: { role: "guest" } as const };
  if (!("access" in permission)) throw new Error(`Cannot establish owner API session: ${permission.status}`);
  runtime.setSession({ epoch: 1, access: permission.access });

  let mounted: { card: Card; details: HTMLElement } | undefined;
  window.contractHost = {
    async mountSpool(code, view) {
      const spool = await runtime.place("filament", "filament-spool");
      spool.setAttribute("spool-code", code);
      if (view) spool.setAttribute("view", view);
      main.append(spool);
    },
    async mountCard({ name, model, state }) {
      const card = await runtime.place("printers", "printers-card");
      if (!isCard(card)) throw new Error("Printers card is missing its placement contract");
      card.setAttribute("printer-name", name);
      card.setAttribute("model-name", model);
      card.setAttribute("state", state);
      main.append(card);
      const parts = cardParts();
      card.setCardParts(parts);
      mounted = { card, details: parts.details };
    },
    async placeCardSpool(code) {
      if (!mounted) throw new Error("Mount a card before placing a spool");
      try {
        const spool = await mounted.card.placeSpool();
        spool.setAttribute("spool-code", code);
        mounted.details.append(spool);
        return spool.localName;
      } catch (error) {
        if (error instanceof RuntimeError) return error.code;
        throw error;
      }
    },
  };
}
