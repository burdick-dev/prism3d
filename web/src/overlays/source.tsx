import { useEffect, useState } from "react";
import type { Camera } from "../workshop/data/camera";
import { type OverlayData, OverlayGraphics } from "./graphics";
import { OverlayMedia } from "./media";
import { parseOverlay } from "./options";
import "./media.css";

type Shared = {
  data: OverlayData;
  camera?: Pick<Camera, "kind" | "orientation" | "mjpeg_fallback">;
};

const refreshMs = 2000;

export async function readShared(token: string, request: AbortController) {
  const deadline = setTimeout(() => request.abort(), 5000);
  try {
    const response = await fetch("/api/overlay", {
      credentials: "omit",
      redirect: "error",
      cache: "no-store",
      signal: request.signal,
      headers: { Authorization: `Bearer ${token}` },
    });
    return { next: response.ok ? await response.json() : null, denied: response.status === 401 };
  } catch {
    return { next: null, denied: false };
  } finally {
    clearTimeout(deadline);
  }
}

/** No workshop requests, redirects or stored credentials. A failure clears
 * the entire output, including a still-playing camera, before retrying. */
function useShared(token: string) {
  const [shared, setShared] = useState<Shared | null>(null);
  useEffect(() => {
    if (!token) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout>;
    let request: AbortController;
    async function read() {
      request = new AbortController();
      const { next, denied } = await readShared(token, request);
      if (stopped) return;
      setShared(next);
      if (!denied) timer = setTimeout(read, refreshMs);
    }
    void read();
    return () => {
      stopped = true;
      clearTimeout(timer);
      request.abort();
    };
  }, [token]);
  return shared;
}

function Output({ token }: { token: string }) {
  const [options] = useState(() => parseOverlay(window.location.search));
  const shared = useShared(token);
  if (!shared) return null;
  return (
    <div className="obs-source" data-layout={options.layout}>
      <OverlayGraphics options={options} data={shared.data}>
        {options.video && shared.camera && <OverlayMedia token={token} camera={shared.camera} fps={options.fps} />}
      </OverlayGraphics>
    </div>
  );
}

export function OverlaySource() {
  const [token, setToken] = useState(() => window.location.hash.slice(1));
  useEffect(() => {
    const change = () => setToken(window.location.hash.slice(1));
    window.addEventListener("hashchange", change);
    return () => window.removeEventListener("hashchange", change);
  }, []);
  return <Output key={token} token={token} />;
}
