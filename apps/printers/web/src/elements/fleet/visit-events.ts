type VisitEvents = {
  returned: EventListener;
  recheck: EventListener;
  disclose: EventListener;
  camera: EventListener;
  interaction: EventListener;
  leave: () => void;
  restored: (event: PageTransitionEvent) => void;
};

export function listenToFleet(host: HTMLElement, listeners: VisitEvents, signal: AbortSignal) {
  const options = { signal };
  const view = host.ownerDocument.defaultView;
  host.addEventListener("printers-fleet-return", listeners.returned, options);
  host.addEventListener("printers-prusa-recheck", listeners.recheck, options);
  host.addEventListener("printers-card-disclosure", listeners.disclose, options);
  host.addEventListener("printers-camera-action", listeners.camera, options);
  host.addEventListener("focusin", listeners.interaction, options);
  host.addEventListener("pointerdown", listeners.interaction, options);
  view?.addEventListener("focus", listeners.recheck, options);
  view?.addEventListener("pagehide", listeners.leave, options);
  view?.addEventListener("pageshow", listeners.restored, options);
  host.ownerDocument.addEventListener("visibilitychange", listeners.recheck, options);
}
