import { useEffect, useState } from "react";

/**
 * Another tab can switch the profile while this one is in the background. Put
 * `check` in the query key and conceal private content until the new read ends.
 */
export function useRecheck() {
  const [hidden, setHidden] = useState(document.hidden);
  const [check, setCheck] = useState(0);
  useEffect(() => {
    const hide = () => setHidden(true);
    function verify() {
      setHidden(document.hidden);
      if (!document.hidden) setCheck((value) => value + 1);
    }
    const restore = (event: PageTransitionEvent) => {
      if (event.persisted) verify();
    };
    document.addEventListener("visibilitychange", verify);
    window.addEventListener("pagehide", hide);
    window.addEventListener("pageshow", restore);
    window.addEventListener("focus", verify);
    return () => {
      document.removeEventListener("visibilitychange", verify);
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("pageshow", restore);
      window.removeEventListener("focus", verify);
    };
  }, []);
  return { hidden, check, recheck: () => setCheck((value) => value + 1) };
}
