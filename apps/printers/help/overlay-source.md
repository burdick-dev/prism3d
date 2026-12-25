---
id: printers.overlay-source
title: Choose an overlay source
---

In the [OBS overlay builder](help:printers.streaming-overlays), an Admin uses **Source** to select one shared printer. If the list is empty, [connect a printer on your network](help:printers.connect#add-a-printer-on-your-network). Personal Prusa Connect printers and Buddy3D cameras are not shared sources.

## Set the output size

Choose **Landscape** for 1920 × 1080 or **Portrait** for 1080 × 1920. Use the same dimensions in OBS. Adjust **Text size** and check that the readings fit in [Preview](help:printers.overlay-preview).

## Include or omit video

**Include camera video** is available only with a supported shared camera. Turn it off to send just the [details you select](help:printers.overlay-details) on a transparent background.

**Frame rate** applies to this overlay, not to other viewers or the printer. A limit on RTSP or WebRTC video shows only key frames. Choose **Original** for smoother playback.
