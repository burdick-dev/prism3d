import { type MouseEvent, useCallback, useEffect, useRef, useState } from "react";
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
  const restoreFocus = useRef(false);
  const navigation = useRef<HTMLElement>(null);

  const trackCategoryLink = useCallback((link: HTMLAnchorElement | null) => {
    if (!link) return;
    return () => {
      // Ref cleanup runs before React removes a category that has become unavailable.
      if (document.activeElement === link) restoreFocus.current = true;
    };
  }, []);

  useEffect(() => {
    function restore() {
      const category = readCategory();
      if (category === requested) return;
      restoreFocus.current = true;
      setRequested(category);
    }
    window.addEventListener("popstate", restore);
    return () => window.removeEventListener("popstate", restore);
  }, [requested]);

  useEffect(() => {
    if (!restoreFocus.current) return;
    restoreFocus.current = false;
    navigation.current?.querySelector<HTMLElement>('[aria-current="page"]')?.focus();
  });

  function follow(event: MouseEvent<HTMLAnchorElement>, category: Category) {
    if (!followInPlace(event)) return;
    event.preventDefault();
    if (requested === category) return;
    window.history.pushState(null, "", settingsPath(category));
    setRequested(category);
  }

  return { requested, navigation, follow, trackCategoryLink };
}
