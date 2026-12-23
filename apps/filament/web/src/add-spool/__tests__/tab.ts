const real = window.open;

export function restoreLabelPopup() {
  window.open = real;
}

export function labelPopup() {
  const tabs: { location: { href: string }; closed: boolean; close: () => void }[] = [];
  // Only location.href and close are used by the label path; Happy DOM does not open a browsing context.
  window.open = (() => {
    const tab = { location: { href: "" }, closed: false, close: () => Object.assign(tab, { closed: true }) };
    tabs.push(tab);
    return tab;
  }) as unknown as typeof window.open;
  return tabs;
}
