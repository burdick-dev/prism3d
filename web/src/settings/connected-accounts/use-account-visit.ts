import { useEffect, useState } from "react";

// A tab can return to a different workshop session. Key the entire private flow
// by visit so that discovery, drafts and in-flight requests are discarded together.
export function useAccountVisit() {
  const [visit, setVisit] = useState(0);
  const [hidden, setHidden] = useState(document.hidden);
  useEffect(() => {
    function refresh() {
      setHidden(document.hidden);
      if (!document.hidden) setVisit((value) => value + 1);
    }
    const hide = () => setHidden(true);
    const restore = (event: PageTransitionEvent) => {
      if (event.persisted) refresh();
    };
    window.addEventListener("focus", refresh);
    window.addEventListener("pagehide", hide);
    window.addEventListener("pageshow", restore);
    document.addEventListener("visibilitychange", refresh);
    return () => {
      window.removeEventListener("focus", refresh);
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("pageshow", restore);
      document.removeEventListener("visibilitychange", refresh);
    };
  }, []);
  return hidden ? null : visit;
}
