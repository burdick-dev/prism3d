import { createContext } from "react";

/** A hidden pane can keep a dialog's draft mounted, but not its modal focus trap. */
export const DialogVisibility = createContext(true);
