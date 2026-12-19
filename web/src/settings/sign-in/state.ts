import { useEffect, useState } from "react";
import { signInToSettings } from "../paths";
import { type Read, readSettings, savePolicy } from "./requests";
import { needPasskeys, unchanged, unread } from "./sign-in";

/** The sign-in settings, read once on mount, and the Require sign-in switch's change. */
export function useSignInSettings() {
  const [read, setRead] = useState<Read | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let active = true;
    void readSettings().then((answer) => {
      if (!active) return;
      if (answer === "signed-out") signInToSettings();
      else if (answer === null) setNotice(unread);
      else setRead(answer);
    });
    return () => {
      active = false;
    };
  }, []);

  async function toggle(current: Read) {
    setBusy(true);
    setNotice(null);
    const result = await savePolicy(!current.required);
    setBusy(false);
    if (result.kind === "unauthorized") signInToSettings();
    else if (result.kind === "saved") setRead({ ...current, required: !current.required });
    else setNotice(result.kind === "conflict" ? needPasskeys : unchanged);
  }

  return { read, notice, busy, toggle };
}
