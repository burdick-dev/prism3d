import "@fontsource-variable/figtree";
import "./src/tokens.css";
import "./src/styles.css";
import { createRoot } from "react-dom/client";
import { WorkshopAccess } from "./src/access";
import { initializeLitSlice, placePublished } from "./src/lit-slice/document";
import { WorkshopScreen } from "./src/workshop/screen";

// Test-only entry for the landed fleet, not the release app. Keep its React bridge
// and mount the real Lit card through the bare document's publication map.
const root = document.getElementById("printers");
if (!root) throw new Error("Missing Printers mount point");

initializeLitSlice();
await placePublished("printers", "printers-card");
createRoot(root).render(
  <WorkshopAccess>
    <WorkshopScreen />
  </WorkshopAccess>,
);
