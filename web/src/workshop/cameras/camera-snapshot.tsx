import { useEffect, useState } from "react";
import { cameraCertificateMessage, cameraPath, failedAs } from "../data/camera-stream";
import type { Camera } from "../data/printers";

type Picture = { url: string; receivedAt: number };

async function fetchPicture(path: string, signal: AbortSignal) {
  const response = await fetch(path, { signal, credentials: "same-origin" });
  if (response.ok) return response.blob();
  if (response.status === 502) {
    const body = (await response.json()) as { error?: string };
    if (failedAs(body.error) === "certificate") return "certificate";
  }
  return null;
}

function useSnapshot(path: string, interval: number, personal: boolean) {
  const [picture, setPicture] = useState<Picture | null>(null);
  const [failure, setFailure] = useState<"unavailable" | "certificate" | null>(null);
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    const controller = new AbortController();
    let current: string | undefined;
    let next: ReturnType<typeof setTimeout> | undefined;

    function discard() {
      if (current) URL.revokeObjectURL(current);
      current = undefined;
    }

    function show(image: Blob) {
      discard();
      current = URL.createObjectURL(image);
      const receivedAt = Date.now();
      setPicture({ url: current, receivedAt });
      setNow(receivedAt);
      setFailure(null);
    }

    async function refresh() {
      const image = await fetchPicture(path, controller.signal).catch(() => null);
      if (controller.signal.aborted) return;
      if (image === "certificate") {
        discard();
        setPicture(null);
        setFailure(image);
      } else if (image) {
        show(image);
      } else {
        if (personal) {
          discard();
          setPicture(null);
        }
        setFailure("unavailable");
      }
      next = setTimeout(() => void refresh(), interval * 1000);
    }

    void refresh();
    const clock = setInterval(() => setNow(Date.now()), 1000);
    return () => {
      controller.abort();
      clearTimeout(next);
      clearInterval(clock);
      discard();
    };
  }, [path, interval, personal]);
  return { picture, age: picture ? Math.max(0, Math.floor((now - picture.receivedAt) / 1000)) : 0, failure };
}

const snapshotPlaceholder = {
  certificate: cameraCertificateMessage,
  unavailable: "Snapshot unavailable",
};

export function CameraSnapshot({
  printerId,
  name,
  interval,
  buddy,
}: {
  printerId: string;
  name: string;
  interval: number;
  buddy?: Camera["buddy"];
}) {
  const { picture, age, failure } = useSnapshot(`${cameraPath(printerId, buddy)}/snapshot`, interval, !!buddy);
  return (
    <figure className="camera-snapshot" aria-label={`Camera snapshot, ${name}`}>
      {picture ? (
        <>
          <img src={picture.url} alt={`Snapshot from ${name}`} draggable={false} />
          <figcaption className="camera-snapshot-age">Snapshot · {age} s ago</figcaption>
        </>
      ) : (
        <p className="camera-placeholder">{failure ? snapshotPlaceholder[failure] : "Getting a snapshot…"}</p>
      )}
    </figure>
  );
}
