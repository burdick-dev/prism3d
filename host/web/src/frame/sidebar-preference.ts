const key = "prism3d.sidebar";

export function readCollapsed(page: Document) {
  try {
    return page.defaultView?.localStorage.getItem(key) === "collapsed";
  } catch {
    return false;
  }
}

export function saveCollapsed(page: Document, collapsed: boolean) {
  try {
    page.defaultView?.localStorage.setItem(key, collapsed ? "collapsed" : "expanded");
  } catch {
    // The sidebar still works for the current page when the browser blocks storage.
  }
}
