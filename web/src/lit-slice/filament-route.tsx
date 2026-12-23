import { useEffect } from "react";
import { type AccessFailure, WorkshopAccess } from "../access";
import { appPath } from "../app-path";
import { FilamentApp } from "../filament/app";
import { queryClient } from "../filament/data/query";
import { useFilamentCapabilities, useHomeAssistantApp, useStandaloneFilament } from "../filament/host";
import { LitSettings } from "../settings/lit-route";
import { Shell } from "../shell";
import { SignIn } from "../sign-in/sign-in";

/** The release owns access and placement; the legacy inventory screens own their routes. */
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
          <LitSettings />
        </Shell>
      ) : (
        <FilamentScreen />
      )}
    </WorkshopAccess>
  );
}

export function FilamentScreen() {
  const { product } = useFilamentCapabilities();
  return (
    <Shell current="Filament" product={product}>
      <FilamentApp />
    </Shell>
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
