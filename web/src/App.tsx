import { lazy, Suspense } from "react";
import { useAccess } from "./access";
import { Settings } from "./settings/settings";
import { Shell } from "./shell";
import { SignIn } from "./sign-in/sign-in";
import { WorkshopScreen } from "./workshop/screen";

const Timelapses = lazy(async () => ({ default: (await import("./timelapses/timelapses")).Timelapses }));

export function App() {
  const access = useAccess();
  if (window.location.pathname === "/login") return <SignIn />;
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
