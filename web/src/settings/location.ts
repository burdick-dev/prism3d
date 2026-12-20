import { type MouseEvent, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { type Category, categories, settingsPath } from "./paths";

function readCategory() {
  const key = new URLSearchParams(window.location.search).get("category");
  return categories.find((category) => category.key === key)?.key ?? "workshop";
}

function followInPlace(event: MouseEvent<HTMLAnchorElement>) {
  const modified = [event.metaKey, event.ctrlKey, event.shiftKey, event.altKey].some(Boolean);
  return !event.defaultPrevented && event.button === 0 && !modified;
}

export function useSettingsLocation() {
  const [requested, setRequested] = useState(readCategory);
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
      const category = readCategory();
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
    focusCurrentLink();
  }, [focusCurrentLink, requested]);

  function follow(event: MouseEvent<HTMLAnchorElement>, category: Category) {
    if (!followInPlace(event)) return;
    event.preventDefault();
    if (requested === category) return;
    window.history.pushState(null, "", settingsPath(category));
    setRequested(category);
  }

  return { requested, navigation, follow, trackCategoryLink };
}
