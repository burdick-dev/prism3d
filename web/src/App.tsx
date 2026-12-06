import { Settings } from "./settings/settings";
import { Shell } from "./shell";
import { SignIn } from "./sign-in/sign-in";
import { WorkshopScreen } from "./workshop/screen";

export function App() {
  if (window.location.pathname === "/login") return <SignIn />;
  const settings = window.location.pathname === "/settings";
  return (
    <Shell current={settings ? "Settings" : "Printers"}>
      {settings ? <Settings /> : <WorkshopScreen />}
    </Shell>
  );
}
