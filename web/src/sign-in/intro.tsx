import { useStandaloneFilament } from "../filament/host";
import { projectDestination } from "../projects/paths";

export function Intro({ setup, passkeys, next }: { setup: boolean; passkeys: boolean; next: string }) {
  const standalone = useStandaloneFilament();
  const product = standalone ? "Filament by Prism3D" : "Prism3D";
  const installation = standalone ? "Filament" : "this workshop";
  const how = passkeys ? "make a passkey on this device" : "sign in with an account you have";
  const destination = standalone ? null : projectDestination(next);
  return (
    <>
      <p className="brand-name">{product}</p>
      <h1>{setup ? `Set up ${installation}` : "Sign in"}</h1>
      <p>
        {setup
          ? `Enter the setup code printed in the server's log, choose the name people here will see, and ${how}. This first profile becomes ${standalone ? "a Filament Admin" : "the workshop Admin"}.`
          : `Use ${passkeys ? "a passkey or " : ""}an account ${installation} already accepts. ${product} does not keep a password.`}
      </p>
      {destination && (
        <p>
          {destination} requires sign-in, even when the rest of the workshop is open. <a href="/">Back to workshop</a>
        </p>
      )}
    </>
  );
}
