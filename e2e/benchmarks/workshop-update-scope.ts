import { expect, type Page } from "@playwright/test";
import { FLEET_SIZE } from "./workshop-fixture";

export type TickEvidence = {
  progress: number;
  bed: number;
  cards: number;
  progressMutations: number;
  bedMutations: number;
  unrelated: string[];
  sameCards: boolean;
};

/** Observe the same visible outcomes in both builds. Ignore ranges of Lit comment markers, not DOM changes. */
export async function observeUpdates(page: Page) {
  return page.evaluateHandle((size) => {
    const main = document.querySelector("main");
    if (!main) throw new Error("Missing rendered workshop");
    const articles = () => Array.from(main.querySelectorAll("article"));
    const cards = articles();
    if (cards.length !== size) throw new Error("The update measurement requires the complete fleet");
    const bar = (card: Element) => card.querySelector('[role="progressbar"][aria-label="Job progress"]');
    const bedTile = (card: Element) => card.querySelector('[title="Bed"]')?.closest("button");
    const watched = cards.map((card) => ({
      progress: bar(card),
      bed: bedTile(card),
      progressText: card.querySelector(".job-state strong"),
    }));
    let progressMutations = 0;
    let bedMutations = 0;
    let unrelated: string[] = [];

    function observe(records: MutationRecord[]) {
      for (const mutation of records) {
        if (mutation.target.nodeType === Node.COMMENT_NODE) continue;
        if (mutation.type === "childList" && [...mutation.addedNodes, ...mutation.removedNodes].every((node) => node.nodeType === Node.COMMENT_NODE)) continue;
        if (watched.some(({ progress, progressText }) => progress?.contains(mutation.target) || progressText?.contains(mutation.target))) {
          progressMutations++;
        } else if (watched.some(({ bed }) => bed?.contains(mutation.target))) {
          bedMutations++;
        } else {
          const target = mutation.target instanceof Element ? mutation.target : mutation.target.parentElement;
          unrelated.push(`${mutation.type}:${target?.tagName}:${target?.className}:${mutation.attributeName ?? ""}`);
        }
      }
    }

    const observer = new MutationObserver(observe);
    observer.observe(main, { subtree: true, childList: true, characterData: true, attributes: true, attributeOldValue: true });
    return {
      read(expectedProgress: number, expectedBed: number): TickEvidence {
        observe(observer.takeRecords());
        const current = articles();
        const sample = {
          progress: current.filter((card) => bar(card)?.getAttribute("aria-valuenow") === String(expectedProgress)).length,
          bed: current.filter((card) => bedTile(card)?.querySelector("strong")?.textContent?.trim() === `${expectedBed}°`).length,
          cards: current.length,
          sameCards: current.every((card, index) => card === cards[index]),
          progressMutations,
          bedMutations,
          unrelated,
        };
        progressMutations = 0;
        bedMutations = 0;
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
}
