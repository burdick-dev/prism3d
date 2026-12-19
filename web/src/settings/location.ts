import { type MouseEvent, useEffect, useRef, useState } from "react";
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
  const historyFocus = useRef(false);
  const navigation = useRef<HTMLElement>(null);

  useEffect(() => {
    function restore() {
      historyFocus.current = true;
      setRequested(readCategory());
    }
    window.addEventListener("popstate", restore);
    return () => window.removeEventListener("popstate", restore);
  }, []);

  useEffect(() => {
    if (!historyFocus.current) return;
    historyFocus.current = false;
    navigation.current?.querySelector<HTMLElement>('[aria-current="page"]')?.focus();
  }, [requested]);

  function follow(event: MouseEvent<HTMLAnchorElement>, category: Category) {
    if (!followInPlace(event)) return;
    event.preventDefault();
    if (requested === category) return;
    historyFocus.current = false;
    window.history.pushState(null, "", settingsPath(category));
    setRequested(category);
  }

  return { requested, navigation, follow };
}
