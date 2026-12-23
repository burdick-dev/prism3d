import { expect, test } from "bun:test";
import { waitFor } from "@testing-library/dom";
import { observeColumns } from "../columns";

type LayoutElement = HTMLElement & { readonly style: CSSStyleDeclaration };

function card(height: number): LayoutElement {
  const node = document.createElement("section");
  const size = () => (node.hidden ? 0 : height);
  Object.defineProperty(node, "offsetHeight", { get: size });
  node.getBoundingClientRect = () => new DOMRect(0, 0, 300, size());
  return node;
}

class Measurements implements ResizeObserver {
  readonly observing = new Set<Element>();

  constructor(private readonly changed: ResizeObserverCallback) {}

  observe(node: Element) {
    this.observing.add(node);
  }

  unobserve(node: Element) {
    this.observing.delete(node);
  }

  disconnect() {
    this.observing.clear();
  }

  resize(target: Element) {
    const entry: ResizeObserverEntry = {
      target,
      contentRect: target.getBoundingClientRect(),
      borderBoxSize: [],
      contentBoxSize: [],
      devicePixelContentBoxSize: [],
    };
    this.changed([entry], this);
  }
}

test("wide Settings pack visible cards; a phone and a removed card restore normal flow", async () => {
  const root = document.createElement("div");
  const grid = document.createElement("div");
  grid.className = "settings-page-columns";
  grid.style.setProperty("--columns", "2");
  grid.style.columnGap = "20px";
  root.append(grid);
  const [first, second, third, hidden] = [card(280), card(100), card(150), card(180)];
  if (!first || !second || !third || !hidden) throw new Error("Expected four layout cards");
  hidden.hidden = true;
  grid.append(first, second, third, hidden);
  document.body.append(root);
  let observer: Measurements | undefined;
  const Original = globalThis.ResizeObserver;
  globalThis.ResizeObserver = class extends Measurements {
    constructor(changed: ResizeObserverCallback) {
      super(changed);
      observer = this;
    }
  };
  const stop = observeColumns(root);
  globalThis.ResizeObserver = Original;
  try {
    if (!observer) throw new Error("Expected Settings to observe its card grid");
    observer.resize(grid);
    expect(grid.hasAttribute("data-packed")).toBe(true);
    expect(first.style.gridColumn).toBe("1");
    expect(second.style.gridColumn).toBe("2");
    expect(third.style.gridColumn).toBe("2");
    expect(third.style.gridRow).toBe("121 / span 150");
    expect(hidden.style.gridRow).toBe("");
    expect([...grid.children]).toEqual([first, second, third, hidden]);

    grid.style.setProperty("--columns", "1");
    observer.resize(grid);
    expect(grid.hasAttribute("data-packed")).toBe(false);
    expect(third.style.gridRow).toBe("");
    expect(third.style.gridColumn).toBe("");

    third.remove();
    await waitFor(() => expect(observer?.observing.has(third)).toBe(false));
  } finally {
    stop();
    root.remove();
  }
  expect(observer?.observing.size).toBe(0);
});
