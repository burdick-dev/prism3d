import { useLayoutEffect, useRef } from "react";
import { mountSignIn } from "../../../host/web/src/sign-in/mount";
import { useStandaloneFilament } from "../filament/host";

// The existing React entries still own the route until the Host document takes over.
export function SignIn() {
  const standalone = useStandaloneFilament();
  const slot = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const signIn = slot.current && mountSignIn(slot.current, standalone ? "filament" : "workshop");
    return () => signIn?.remove();
  }, [standalone]);
  return <div ref={slot} />;
}
