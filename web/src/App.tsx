import { useAccess } from "./access";
import { appPath } from "./app-path";
import { PrintersPage, type PrintersRoute } from "./lit-slice/printers-route";
import { LitSettings } from "./lit-slice/settings-route";
import { Shell } from "./shell";
import { SignIn } from "./sign-in/sign-in";

export function App() {
  const access = useAccess();
  const path = appPath();
  if (path === "/login") return <SignIn />;
  const printerId = access.role === "admin" ? /^\/plate-check\/([\w-]+)$/.exec(path)?.[1] : undefined;
  const route: PrintersRoute = printerId
    ? "/plate-check/{id}"
    : path === "/timelapses" && access.role === "admin"
      ? path
      : "/";
  const settings = path === "/settings";
  return (
    <Shell current={settings ? "Settings" : "Printers"}>
      {settings ? <LitSettings /> : <PrintersPage path={route} printerId={printerId} />}
    </Shell>
  );
}
