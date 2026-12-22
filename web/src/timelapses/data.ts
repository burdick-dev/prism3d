import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { appHref } from "../app-path";
import { settingsRequest } from "../settings/paths";
import { refresh, workshopClient } from "../workshop/data/query";

export type Printer = {
  id: string;
  name: string;
  bambu: boolean;
  mode: "off" | "layers" | "bambu";
};

export type Setting = Pick<Printer, "id" | "mode"> & { expected: Printer["mode"] };

export type Render = {
  id: string;
  progress: number;
  state: "queued" | "running" | "failed";
  error: string | null;
};

export type Clip = {
  id: string;
  revision: string;
  incomplete: boolean;
  printer_id: string;
  printer_name: string;
  name: string;
  kind: "bambu" | "layers" | "edited";
  created_at: number;
  layers: number | null;
  duration: number | null;
  state: "capturing" | "processing" | "review" | "ready" | "failed";
  error: string | null;
  choices: { id: string; name: string }[];
  render: Render | null;
};

type Library = { printers: Printer[]; clips: Clip[] };
const key = ["timelapses"] as const;
const root = "/api/printers/timelapses";
export const refreshLibrary = () => refresh(key);

export const source = { bambu: "Bambu native", layers: "Layer capture", edited: "Edited" };
export const recorded = (clip: Clip) => new Date(clip.created_at * 1000).toLocaleString();
export const seconds = (duration: number) => `${Number(duration.toFixed(3))} s`;
const clipPath = (clip: Clip) => `${root}/${encodeURIComponent(clip.id)}`;
export const videoUrl = (clip: Clip) =>
  appHref(`${clipPath(clip)}/video?revision=${encodeURIComponent(clip.revision)}`);

export function useVideo(src?: string) {
  const player = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const video = player.current;
    if (!video || !src) return;
    video.src = src;
    return () => {
      // A detached video can keep requesting chunks after it leaves the viewport.
      video.removeAttribute("src");
      video.load();
    };
  }, [src]);
  return player;
}

export function rendering(clip: Clip) {
  return clip.render?.state === "queued" || clip.render?.state === "running";
}

function pending(clip: Clip) {
  return clip.state === "capturing" || clip.state === "processing" || rendering(clip);
}

async function read(signal: AbortSignal): Promise<Library> {
  const response = await settingsRequest(root, { signal });
  const body = response.ok ? await response.json() : null;
  if (!Array.isArray(body?.printers) || !Array.isArray(body.clips)) throw new Error("Unavailable library");
  return body;
}

export function useTimelapses() {
  return useQuery(
    {
      queryKey: key,
      queryFn: ({ signal }) => read(signal),
      staleTime: 0,
      gcTime: 0,
      // A new print can begin while the gallery is open and empty.
      refetchInterval: ({ state }) => (state.data?.clips.some(pending) ? 2000 : 15000),
    },
    workshopClient,
  );
}

export class Conflict extends Error {}

type Change =
  | { type: "settings"; printers: Setting[] }
  | { type: "render"; clip: Clip; body: FormData }
  | { type: "attach"; clip: Clip; choice_id: string }
  | { type: "cancel"; clip: Clip; render_id: string }
  | { type: "retry" | "delete"; clip: Clip };

function json(data: object, method = "POST") {
  return { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(data) };
}

function write(change: Change) {
  if (change.type === "settings") {
    return settingsRequest(`${root}/settings`, json({ printers: change.printers }, "PUT"));
  }
  const path = clipPath(change.clip);
  switch (change.type) {
    case "delete":
      return settingsRequest(path, { method: "DELETE" });
    case "render":
      return settingsRequest(`${path}/render`, {
        method: "POST",
        headers: { "X-Prism3D-Timelapse": "1", "X-Prism3D-Timelapse-Revision": change.clip.revision },
        body: change.body,
      });
    case "cancel":
      return settingsRequest(`${path}/cancel`, json({ render_id: change.render_id }));
    case "attach":
      return settingsRequest(`${path}/attach`, json({ choice_id: change.choice_id }));
    case "retry":
      return settingsRequest(`${path}/retry`, json({}));
  }
}

export function useChange() {
  return useMutation(
    {
      networkMode: "always",
      gcTime: 0,
      retry: false,
      mutationFn: async (change: Change) => {
        const response = await write(change);
        if (response.status === 409) throw new Conflict();
        if (!response.ok) throw new Error("Change not accepted");
      },
      onError: (error) => {
        if (error instanceof Conflict) return refreshLibrary();
        return undefined;
      },
      onSuccess: refreshLibrary,
    },
    workshopClient,
  );
}
