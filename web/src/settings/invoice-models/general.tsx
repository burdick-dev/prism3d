import type { MouseEvent, ReactNode } from "react";
import { settingsPath } from "../paths";

/**
 * A link to Settings → General, where providers are connected. A plain click changes the category
 * in place, as the category links do; a click that opens a new tab is left to the browser.
 */
export function GeneralLink({ className, children }: { className?: string; children: ReactNode }) {
  const href = settingsPath("providers");
  function follow(event: MouseEvent<HTMLAnchorElement>) {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    window.history.pushState(null, "", href);
    window.dispatchEvent(new PopStateEvent("popstate"));
  }
  return (
    <a className={className} href={href} onClick={follow}>
      {children}
    </a>
  );
}
