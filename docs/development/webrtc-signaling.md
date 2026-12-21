# Moonraker WebRTC playback

Prism3D receives WebRTC on the printer service, not in the browser
([#88](https://github.com/burdick-dev/prism3d/issues/88)). Discovery reads only
the webcam list. Viewing a feed or requesting a snapshot starts signaling.
Multiple viewers and snapshots share one WebRTC session. The browser uses
the existing same-origin camera WebSocket and Media Source Extensions,
just as for RTSP. No SDP, camera URL or ICE credential is sent to viewers.

The printer service must be able to reach the printer directly over UDP as
well as HTTP. A reverse proxy on another host, a firewall blocking UDP or
a camera that offers only VP8, H.265 or TURN may prevent playback. There
is no public relay. The two known U1 camera-streamer paths also advertise
`mjpeg_fallback` to the viewer. If setup, playback or decoding fails, the
viewer switches to that camera's MJPEG alternative and updates the label.
Snapshots also have this fallback. No other printer or camera is substituted.

## Wire contracts

| Moonraker service | Endpoint on the validated printer | Exchange |
| --- | --- | --- |
| `webrtc-camerastreamer` | Reported path ending in `/webrtc` | POST JSON `{"type":"request","iceServers":[],"keepAlive":false,"timeout_s":900}`. Read a 200 JSON offer (`type: "offer"`, string `id`, `sdp`). POST JSON `{"type":"answer","id":"…","sdp":"…"}` to **the same URL**. Require 200 with `{}` or `{"type":"ok"}`. |
| `webrtc-go2rtc` | `/api/webrtc?src=<name>` (a proxy prefix is allowed) | POST the local offer as `application/sdp`; read a 201 `application/sdp` answer. No `Location` required. |
| `webrtc-mediamtx` | `/<stream>/whep` (append `/whep` to the stream path if absent) | Same one-POST exchange. Only a canonical session UUID under the exact WHEP path is eligible for cleanup. |

The two JSON acknowledgements differ. Compare [upstream camera-streamer](https://github.com/ayufan/camera-streamer/blob/8197006d0420239be6403682a25aca08b0ab0332/output/webrtc/webrtc.cc)
with [the paxx firmware build pin](https://github.com/paxx12-snapmaker-u1/SnapmakerU1-Extended-Firmware/blob/v2.0.0-paxx12-24/overlays/firmware-extended/60-app-camera/scripts/01-v4l2-mpp.sh),
its [HTTP bridge](https://github.com/paxx12/v4l2-mpp/blob/92795848f5eb886dc6fbbfc9d00c413a5c596a09/apps/stream-http/stream-http.py#L238-L247)
and [signaling handler](https://github.com/paxx12/v4l2-mpp/blob/92795848f5eb886dc6fbbfc9d00c413a5c596a09/apps/stream-webrtc/main.cpp#L256-L298).
The bridge can return HTTP 200 for `{"error":"…"}`. paxx creates a keepalive
channel even with `keepAlive:false` and caps that mode at 15 minutes.
[go2rtc egress](https://github.com/AlexxIT/go2rtc/blob/b9cd0db055c01bc7163070432eec05437a6b66a9/internal/webrtc/server.go#L76-L173)
does not return the session URL [MediaMTX](https://github.com/bluenviron/mediamtx/blob/f3dd8f4f434f2cc1bf5d1f5a2541b7a08fed3a1a/internal/servers/webrtc/http_server.go#L204-L269)
returns. No player-page guessing, arbitrary query parameters, trickle PATCH
or publisher (`dst`, WHIP) requests.

The HTTP client uses discovery's validated origin and direct peer. It keeps
Host and TLS verification, disables proxies, retries and redirects, never
receives a printer key and does not log URLs, SDP or response bodies.
Each POST including body reads has five seconds. The limit is 64 KiB per
body, 10 KiB for an outgoing camera-streamer JSON envelope including escapes.

## Receiving and closing a feed

- The [webrtc-rs protocol core](https://docs.rs/rtc/0.21.4/rtc/) performs
  no network I/O. Prism3D advertises one local UDP socket and uses the
  highest-priority UDP host candidate on the printer's verified address
  (ports 1024–65535; for a numeric loopback origin the signaling and
  media ports must also match). No other ICE candidates, mDNS names or ICE servers
  are passed to the core. If camera-streamer sends its offer before
  gathering candidates, wait for an incoming ICE check from the pinned
  address instead. An explicit list with no permitted candidate fails.
  The socket is connected to the selected address and port for media.
- The receiver accepts a single H.264 video track, 90 kHz clock,
  packetization mode 1. A keepalive data channel may accompany the video.
  Media requires in-band SPS/PPS and an IDR; B-frames are unsupported.
  Eight RTP packets can be reordered. A gap discards the damaged picture
  and waits for another intact keyframe. If the camera negotiated picture
  loss indication, request a keyframe at most once every two seconds while
  waiting. Access units are limited to 8 MiB.
  The RTSP and WebRTC paths share the fMP4 output and JPEG snapshot decoder.
- Setup and waits for each complete frame are bounded. The last viewer
  leaving drops the socket immediately, without the manual-camera linger.
  An expired session ends playback; the U1 alternative or a new viewing
  attempt can then be used. MediaMTX session deletion is best-effort:
  rebuild the session path on the pinned client, never follow a redirect
  or contact a host taken from `Location` or `Link`.

## Tests

Loopback cameras negotiate ICE, DTLS and SRTP and send the repository's
H.264 clip to two viewers and a snapshot request. The browser tests simulate
relay failure and exercise the same-camera fallback. No hardware is required.

```sh
cargo test --locked -p prism3d --lib -- printers::moonraker::webcams:: printers::camera::
cargo test --locked -p prism3d --test moonraker web
```
