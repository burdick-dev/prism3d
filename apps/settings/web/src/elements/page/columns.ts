/** Positions stay independent of DOM order so reading and keyboard order never change. */
export function pack(heights: readonly number[], columns: number, gap: number) {
  const bottoms = Array.from({ length: Math.max(1, columns) }, () => 0);
  return heights.map((height) => {
    const top = Math.min(...bottoms);
    const column = bottoms.indexOf(top);
    bottoms[column] = top + height + gap;
    return { column, top };
  });
}

function arrange(grid: HTMLElement) {
  const style = getComputedStyle(grid);
  const columns = Number.parseInt(style.getPropertyValue("--columns"), 10) || 1;
  const children = [...grid.children].filter((node): node is HTMLElement => node instanceof HTMLElement);
  const visible = children.filter((card) => !card.hidden && card.offsetHeight !== 0);
  const gap = Number.parseFloat(style.columnGap) || 0;
  const height = visible.map((card) => Math.ceil(card.getBoundingClientRect().height));
  const packed = pack(height, columns, gap);
  const slots = new Map(visible.map((card, i) => [card, { slot: packed[i], height: height[i] ?? 0 }]));
  grid.toggleAttribute("data-packed", columns > 1);
  for (const card of children) {
    const entry = columns > 1 ? slots.get(card) : undefined;
    const slot = entry?.slot;
    card.style.gridColumn = slot ? String(slot.column + 1) : "";
    card.style.gridRow = slot && entry ? `${Math.round(slot.top) + 1} / span ${Math.max(1, entry.height)}` : "";
  }
}

function measurementTargets(root: HTMLElement) {
  const grids = [...root.querySelectorAll<HTMLElement>(".settings-page-columns")];
  return new Set(grids.flatMap((grid) => [grid, ...grid.children].filter((node) => node instanceof HTMLElement)));
}

export function observeColumns(root: HTMLElement) {
  if (typeof ResizeObserver === "undefined") return () => {};
  let observed = new Set<HTMLElement>();
  const resize = new ResizeObserver((changes) => {
    const grids = new Set(changes.map(({ target }) => target.closest<HTMLElement>(".settings-page-columns")));
    for (const grid of grids) if (grid) arrange(grid);
  });
  function refresh() {
    const current = measurementTargets(root);
    for (const child of observed) if (!current.has(child)) resize.unobserve(child);
    for (const child of current) if (!observed.has(child)) resize.observe(child);
    observed = current;
  }
  const mutations = new MutationObserver(refresh);
  mutations.observe(root, { childList: true, subtree: true });
  refresh();
  return () => {
    mutations.disconnect();
    resize.disconnect();
  };
}
