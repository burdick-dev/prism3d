import { lazy, type ReactNode, Suspense, useEffect } from "react";
import { type AccessFailure, signInHere, useAccess, WorkshopAccess } from "../access";
import { appPath } from "../app-path";
import { Shell } from "../shell";
import { SignIn } from "../sign-in/sign-in";
import { ADD_SPOOL, AddSpool } from "./add-spool/add-spool";
import { Catalog } from "./catalog/catalog";
import { ColorPage } from "./color-page/color-page";
import { startChanges } from "./data/changes";
import { navigate, useArrivalFocus, useArrivals, usePlace, useTopOn } from "./data/location";
import { queryClient } from "./data/query";
import { CATALOG, mySpoolsAddress } from "./data/remembered-search";
import { FilamentPage } from "./filament-page/filament-page";
import { useFilamentCapabilities, useHomeAssistantApp, useStandaloneFilament } from "./host";
import { IMPORT_SPOOLS, ImportSpools } from "./import/import";
import { ADD_FROM_INVOICE, AddFromInvoice } from "./invoice/add-from-invoice";
import { Link } from "./link";
import { MY_SPOOLS, MySpools } from "./my-spools/my-spools";
import { OnePlace } from "./places/one-place";
import { PLACES, Places } from "./places/places";
import { RECEIVE, Receive } from "./receive/receive";
import { SpoolPage } from "./spool-page/spool-page";

export { CATALOG };

const COLORS = `${CATALOG}/colors`;
const Settings = lazy(() => import("../settings/settings").then(({ Settings }) => ({ default: Settings })));

export function FilamentRoot() {
  const standalone = useStandaloneFilament();
  const ingress = useHomeAssistantApp();
  const path = appPath();
  if (!ingress && path === "/login") return <SignIn />;
  const settings = standalone && path === "/settings";
  return (
    <WorkshopAccess requireProfile={settings} ingressFailure={IngressFailure}>
      {settings ? (
        <Shell current="Settings" product="filament">
          <Suspense fallback={<p role="status">Loading settings…</p>}>
            <Settings />
          </Suspense>
        </Shell>
      ) : (
        <FilamentScreen />
      )}
    </WorkshopAccess>
  );
}

const ingressFailures = {
  401: {
    heading: "Filament can't tell who you are",
    message:
      "Filament uses your Home Assistant account. Your Home Assistant session has ended, or this request arrived without your account, so nothing is shown. Open Filament from the Home Assistant sidebar again. There is no separate Filament sign-in in this app.",
  },
  403: {
    heading: "You don't have access to Filament",
    message:
      "Home Assistant signed you in, but your account isn't allowed to open Filament. Ask a Home Assistant administrator to give you access. There is no separate Filament sign-in in this app.",
  },
  503: {
    heading: "Filament can't check your access right now",
    message:
      "Home Assistant didn't answer when Filament checked your account, so nothing is shown. This usually clears up on its own. Try again in a moment.",
  },
};

function IngressFailure({ status, retry }: AccessFailure) {
  const { heading, message } = ingressFailures[status];
  useEffect(() => queryClient.clear(), []);
  return (
    <Shell current={null} product="filament">
      <div className="filament">
        <header className="filament-header">
          <h1>Filament</h1>
        </header>
        <section className="card" role="alert">
          <h2 style={{ font: "var(--type-card-title)" }}>{heading}</h2>
          <p className="quiet" style={{ font: "var(--type-body)" }}>
            {message}
          </p>
          {status !== 403 && (
            <div className="actions">
              <button type="button" className="link" onClick={retry}>
                Try again
              </button>
            </div>
          )}
        </section>
      </div>
    </Shell>
  );
}

function useInventoryRedirect(path: string, search: string) {
  const ingress = useHomeAssistantApp();
  // A successful retry at the ingress root has not had the server's usual /filament redirect.
  const root = path === "/filament" || (ingress && !path);
  const scanned = scannedSpool(path);
  useEffect(() => {
    if (root) navigate(search ? MY_SPOOLS + search : mySpoolsAddress(), true);
    else if (scanned !== null) navigate(`/filament/spools/${scanned}`, true);
  }, [root, scanned, search]);
  return root || scanned !== null;
}

/** The filament app at /filament (ADR 0008): your spools, the catalog, each filament's page and places. */
export function FilamentApp() {
  const { path, search } = usePlace();
  useArrivals(path);
  const redirecting = useInventoryRedirect(path, search);
  const guest = useAccess().role === "guest";
  const page =
    guest && [ADD_SPOOL, IMPORT_SPOOLS, ADD_FROM_INVOICE, RECEIVE].includes(path)
      ? {
          key: path,
          view: (
            <p>
              <a href={signInHere()}>Sign in</a> to change filament inventory.
            </p>
          ),
        }
      : pageAt(path, search);
  useTopOn(page.key);
  useEffect(() => startChanges(), []);
  return <div className="filament">{redirecting ? null : page.view}</div>;
}

export function FilamentScreen() {
  const { product } = useFilamentCapabilities();
  return (
    <Shell current="Filament" product={product}>
      <FilamentApp />
    </Shell>
  );
}

/**
 * The page at `path`, and a key that changes when a page opened from a list does, so it starts at
 * its top. The lists keep an empty key, so Back returns to where the list was.
 */
function pageAt(path: string, search: string): { key: string; view: ReactNode } {
  if (path === MY_SPOOLS) return { key: "", view: <MySpools search={search} /> };
  if (path === ADD_SPOOL) return { key: path + search, view: <AddSpool search={search} /> };
  if (path === IMPORT_SPOOLS) return { key: path, view: <ImportSpools /> };
  if (path === ADD_FROM_INVOICE) return { key: path, view: <AddFromInvoice /> };
  if (path === RECEIVE) return { key: path + search, view: <Receive key={search} search={search} /> };
  if (path === CATALOG) return { key: "", view: <Catalog search={search} /> };
  if (path === PLACES) return { key: "", view: <Places /> };
  const place = placeKey(path);
  if (place) return { key: path, view: <OnePlace key={place} which={place} search={search} /> };
  const code = spoolCode(path);
  if (code !== null) return { key: path, view: <SpoolPage key={code} code={code} search={search} /> };
  const color = idAfter(path, COLORS);
  if (color) return { key: path, view: <ColorPage key={color} id={color} search={search} /> };
  const id = idAfter(path, CATALOG);
  if (id) return { key: path, view: <FilamentPage key={id} id={id} search={search} /> };
  return { key: path, view: <Lost /> };
}

/** A spool's code, five letters and digits without 0, O, 1, I and L, in either case. */
const CODE = "([A-HJKMNP-Z2-9]{5})";

/** The code in a spool page's address, such as /filament/spools/K7Q2M, in capitals. */
function spoolCode(path: string): string | null {
  return new RegExp(`^/filament/spools/${CODE}$`, "i").exec(path)?.[1]?.toUpperCase() ?? null;
}

/**
 * The code in a library label's short QR link, /filament/s/K7Q2M, which opens that spool's page
 * (ADR 0017). The service sends a link with a number from before codes on to the code's page.
 */
function scannedSpool(path: string): string | null {
  return new RegExp(`^/filament/s/${CODE}$`, "i").exec(path)?.[1]?.toUpperCase() ?? null;
}

/** The place code in a place's address, such as /filament/places/R7K, in capitals (ADR 0021). */
function placeKey(path: string): string | null {
  const match = /^\/filament\/places\/([A-HJKMNP-Z2-9]{3})$/i.exec(path);
  return match?.[1]?.toUpperCase() ?? null;
}

/**
 * The id in a filament's or a color's address, such as /filament/catalog/{id}, or null when the
 * address is not one. An id is escaped, so it never holds a "/" of its own.
 */
function idAfter(path: string, prefix: string): string | null {
  if (!path.startsWith(`${prefix}/`)) return null;
  try {
    return decodeURIComponent(path.slice(prefix.length + 1)) || null;
  } catch {
    // A broken escape such as "%E0%A4" names nothing.
    return null;
  }
}

function Lost() {
  const heading = useArrivalFocus<HTMLHeadingElement>();
  return (
    <div className="empty">
      <h1 ref={heading} tabIndex={-1}>
        Page not found
      </h1>
      <p>There is nothing at this address.</p>
      <Link href={MY_SPOOLS}>Go to my spools</Link>
    </div>
  );
}
