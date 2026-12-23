import { useAccess } from "./access";
import { appPath } from "./app-path";
import { PrintersPage, type PrintersRoute } from "./lit-slice/printers-route";
import { ProductionRoute } from "./lit-slice/production-route";
import { LitSettings } from "./lit-slice/settings-route";
import { Shell } from "./shell";

export function App() {
  const access = useAccess();
  const path = appPath();
  if (path === "/production") {
    return (
      <Shell current="Production">
        <ProductionRoute />
      </Shell>
    );
  }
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
