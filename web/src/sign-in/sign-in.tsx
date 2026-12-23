import { useLayoutEffect, useRef } from "react";
import { defineSignIn } from "../../../host/web/src/sign-in/sign-in";
import { useStandaloneFilament } from "../filament/host";

// The existing React entries still own the route until the Host document takes over.
export function SignIn() {
  const standalone = useStandaloneFilament();
  const slot = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    defineSignIn();
    const signIn = document.createElement("prism3d-sign-in");
    if (standalone) signIn.setAttribute("product", "filament");
    slot.current?.append(signIn);
    return () => signIn.remove();
  }, [standalone]);
  return <div ref={slot} />;
}
