import { createRoot } from "react-dom/client";
import { WorkshopAccess } from "../../../web/src/access";
import { initializeLitSlice, placePublished } from "../../../web/src/lit-slice/document";
import { WorkshopScreen } from "../../../web/src/workshop/screen";
import "@fontsource-variable/figtree";
import "../../../web/src/tokens.css";
import "../../../web/src/styles.css";
import "./host.css";

const root = document.getElementById("printers");
if (!root) throw new Error("Missing Printers mount point");

initializeLitSlice();
await placePublished("printers", "printers-card");
createRoot(root).render(
  <WorkshopAccess>
    <WorkshopScreen />
  </WorkshopAccess>,
);
