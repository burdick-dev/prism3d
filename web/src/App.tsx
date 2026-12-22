import { lazy, Suspense } from "react";
import { useAccess } from "./access";
import { Settings } from "./settings/settings";
import { Shell } from "./shell";
import { SignIn } from "./sign-in/sign-in";
import { WorkshopScreen } from "./workshop/screen";

const Timelapses = lazy(async () => ({ default: (await import("./timelapses/timelapses")).Timelapses }));
const PlateCheck = lazy(async () => ({ default: (await import("./workshop/plate-check/plate-check")).PlateCheck }));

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
  return <Shell current={settings ? "Settings" : "Printers"}>{settings ? <Settings /> : <WorkshopScreen />}</Shell>;
}
