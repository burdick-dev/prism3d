import { type MouseEvent, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { categories, type SettingsView, settingsPath } from "./paths";

function readView(): SettingsView {
  const { search, hash } = window.location;
  const params = new URLSearchParams(search);
  if (
    hash === "#connected-accounts" ||
    hash === "#community-accounts" ||
    params.has("community") ||
    params.has("prusa")
  ) {
    return "accounts";
  }
  if (hash === "#ai-providers") return "providers";
  const key = params.get("category");
  return categories.find((category) => category.key === key)?.key ?? "workshop";
}

// The account hooks read the return once, before layout. Reload and Back must not replay it.
function normalizeReturn(view: SettingsView) {
  const url = new URL(window.location.href);
  if (view === "accounts") {
    url.searchParams.set("category", "general");
    url.hash = "connected-accounts";
  }
  for (const key of ["community", "prusa", "prusa_id"]) url.searchParams.delete(key);
  if (url.href !== window.location.href) window.history.replaceState(window.history.state, "", url);
}

function followInPlace(event: MouseEvent<HTMLAnchorElement>) {
  const modified = [event.metaKey, event.ctrlKey, event.shiftKey, event.altKey].some(Boolean);
  return !event.defaultPrevented && event.button === 0 && !modified;
}

// The other cards load independently and can move a deep link to a different
// column after focus. Follow the layout only until the person takes over.
export function focusSettingsTarget(target: HTMLElement, block: ScrollLogicalPosition) {
  target.focus({ preventScroll: true });
  const reveal = () => target.scrollIntoView({ block });
  reveal();
  const columns = target.closest(".settings-columns");
  if (!columns || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(reveal);
  observer.observe(columns);
  const controller = new AbortController();
  function stop() {
    observer.disconnect();
    controller.abort();
  }
  target.addEventListener("blur", stop, { signal: controller.signal });
  for (const event of ["pointerdown", "wheel", "keydown", "touchstart"]) {
    window.addEventListener(event, stop, { signal: controller.signal, passive: true });
  }
  return stop;
}

export function useSettingsLocation() {
  const [requested, setRequested] = useState(readView);
  useLayoutEffect(() => normalizeReturn(requested), [requested]);
  const removedFocusedLink = useRef(false);
  const followedHistory = useRef(false);
  const navigation = useRef<HTMLElement>(null);

  const focusCurrentLink = useCallback(() => {
    navigation.current?.querySelector<HTMLElement>('[aria-current="page"]')?.focus();
  }, []);

  const trackCategoryLink = useCallback((link: HTMLAnchorElement | null) => {
    if (!link) return;
    return () => {
      // Ref cleanup runs before React removes a category that has become unavailable.
      if (document.activeElement === link) removedFocusedLink.current = true;
    };
  }, []);

  useEffect(() => {
    function restore() {
      const category = readView();
      if (category === requested) return;
      followedHistory.current = true;
      setRequested(category);
    }
    window.addEventListener("popstate", restore);
    return () => window.removeEventListener("popstate", restore);
  }, [requested]);

  // The current link and restored focus should change in the same paint.
  useLayoutEffect(() => {
    if (!removedFocusedLink.current) return;
    removedFocusedLink.current = false;
    focusCurrentLink();
  });

  useEffect(() => {
    if (!followedHistory.current) return;
    followedHistory.current = false;
    // A dialog in the previous category must release focus before history restores it.
    if (requested !== "accounts" && requested !== "providers") focusCurrentLink();
  }, [focusCurrentLink, requested]);

  function follow(event: MouseEvent<HTMLAnchorElement>, category: SettingsView) {
    if (!followInPlace(event)) return;
    event.preventDefault();
    if (requested === category) return;
    window.history.pushState(null, "", settingsPath(category));
    setRequested(category);
  }

  return { requested, navigation, follow, trackCategoryLink };
}
