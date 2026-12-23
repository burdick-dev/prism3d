import { expect, type Page } from "@playwright/test";
import { FLEET_SIZE } from "./workshop-fixture";

export type TickEvidence = {
  progress: number;
  bed: number;
  cards: number;
  progressMutations: number;
  bedMutations: number;
  estimateMutations: number;
  changedEstimates: number;
  sameValueWrites: number;
  unrelated: string[];
  sameCards: boolean;
  sameFocus: boolean;
};

/** Observe the same visible outcomes in both builds. Ignore ranges of Lit comment markers, not DOM changes. */
export async function observeUpdates(page: Page) {
  return page.evaluateHandle((size) => {
    const main = document.querySelector("main");
    if (!main) throw new Error("Missing rendered workshop");
    const articles = () => Array.from(main.querySelectorAll("article"));
    const cards = articles();
    const focused = document.activeElement;
    if (cards.length !== size) throw new Error("The update measurement requires the complete fleet");
    const bar = (card: Element) => card.querySelector('[role="progressbar"][aria-label="Job progress"]');
    const bedTile = (card: Element) => card.querySelector('[title="Bed"]')?.closest("button");
    const estimate = (card: Element) => card.querySelector(".job-left, .printers-job-headline");
    const progressParts = cards.flatMap((card) => [bar(card), card.querySelector(".job-state strong")]);
    const beds = cards.map(bedTile);
    const estimates = cards.map(estimate);
    const estimateValues = () => estimates.map((estimate) => estimate?.textContent?.trim() ?? "");
    let lastEstimates = estimateValues();
    const touches = (watched: readonly (Element | null | undefined)[], node: Node) =>
      watched.some((element) => element?.contains(node));
    let progressMutations = 0;
    let bedMutations = 0;
    let estimateMutations = 0;
    let sameValueWrites = 0;
    let unrelated: string[] = [];

    function markerOnly({ target, type, addedNodes, removedNodes }: MutationRecord) {
      return (
        target.nodeType === Node.COMMENT_NODE ||
        (type === "childList" && [...addedNodes, ...removedNodes].every((node) => node.nodeType === Node.COMMENT_NODE))
      );
    }

    function audit(mutation: MutationRecord) {
      const node = mutation.target;
      if (markerOnly(mutation)) return;
      if (sameValue(mutation)) sameValueWrites++;
      if (touches(progressParts, node)) return void progressMutations++;
      if (touches(beds, node)) return void bedMutations++;
      if (touches(estimates, node)) return void estimateMutations++;
      unrelated.push(describe(mutation));
    }

    function sameValue({ target, type, attributeName, oldValue }: MutationRecord) {
      if (attributeName && target instanceof Element) return target.getAttribute(attributeName) === oldValue;
      return type === "characterData" && target.nodeValue === oldValue;
    }

    function describe({ type, target, attributeName }: MutationRecord) {
      const element = target instanceof Element ? target : target.parentElement;
      return `${type}:${element?.tagName}:${element?.className}:${attributeName ?? ""}`;
    }

    const observe = (records: MutationRecord[]) => records.forEach(audit);

    const observer = new MutationObserver(observe);
    observer.observe(main, {
      subtree: true,
      childList: true,
      characterData: true,
      characterDataOldValue: true,
      attributes: true,
      attributeOldValue: true,
    });
    return {
      read(expectedProgress: number, expectedBed: number): TickEvidence {
        observe(observer.takeRecords());
        const current = articles();
        const shownEstimates = estimateValues();
        const sample = {
          progress: current.filter((card) => bar(card)?.getAttribute("aria-valuenow") === String(expectedProgress))
            .length,
          bed: current.filter(
            (card) => bedTile(card)?.querySelector("strong")?.textContent?.trim() === `${expectedBed}°`,
          ).length,
          cards: current.length,
          sameCards: current.every((card, index) => card === cards[index]),
          sameFocus: focused === document.activeElement,
          progressMutations,
          bedMutations,
          estimateMutations,
          changedEstimates: shownEstimates.filter((shown, index) => shown !== lastEstimates[index]).length,
          sameValueWrites,
          unrelated,
        };
        progressMutations = 0;
        bedMutations = 0;
        estimateMutations = 0;
        sameValueWrites = 0;
        lastEstimates = shownEstimates;
        unrelated = [];
        return sample;
      },
      close() {
        observer.disconnect();
      },
    };
  }, FLEET_SIZE);
}

export function verifyTick(sample: TickEvidence, round: number) {
  expect(sample.progress, `progress on tick ${round}`).toBe(FLEET_SIZE);
  expect(sample.bed, `bed reading on tick ${round}`).toBe(FLEET_SIZE);
  expect(sample.cards).toBe(FLEET_SIZE);
  expect(sample.sameCards, `persistent card identities on tick ${round}`).toBe(true);
  expect(sample.sameFocus, `unchanged focused slot control on tick ${round}`).toBe(true);
}
