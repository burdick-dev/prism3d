import { lazy, Suspense } from "react";
import { useAccess } from "./access";
import { placePublished } from "./lit-slice/document";
import { LitSettings } from "./lit-slice/settings-route";
import { Shell } from "./shell";
import { SignIn } from "./sign-in/sign-in";
import { WorkshopScreen } from "./workshop/screen";

const Timelapses = lazy(async () => ({ default: (await import("./timelapses/timelapses")).Timelapses }));
const PlateCheck = lazy(async () => ({ default: (await import("./workshop/plate-check/plate-check")).PlateCheck }));

const WorkshopCards = lazy(async () => {
  try {
    await placePublished("printers", "printers-card");
    return { default: WorkshopScreen };
  } catch {
    return { default: () => <main role="alert">Printer cards could not load. Reload the page to try again.</main> };
  }
});

export function App() {
  const access = useAccess();
  if (window.location.pathname === "/login") return <SignIn />;
  const printerId = /^\/plate-check\/([\w-]+)$/.exec(window.location.pathname)?.[1];
  if (printerId && access.role === "admin") {
    return (
      <Shell current="Printers">
        <Suspense fallback={<p role="status">Loading plate check…</p>}>
          <PlateCheck printerId={printerId} />
        </Suspense>
      </Shell>
    );
  }
  if (window.location.pathname === "/timelapses" && access.role === "admin") {
    return (
      <Shell current="Printers">
        <Suspense fallback={<p role="status">Loading timelapses…</p>}>
          <Timelapses />
        </Suspense>
      </Shell>
    );
  }
  const settings = window.location.pathname === "/settings";
  return (
    <Shell current={settings ? "Settings" : "Printers"}>
      {settings ? (
        <LitSettings />
      ) : (
        <Suspense fallback={<p role="status">Loading printers…</p>}>
          <WorkshopCards />
        </Suspense>
      )}
    </Shell>
  );
}
