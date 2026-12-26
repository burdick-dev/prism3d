# Find models in Library → Discover

From a fresh checkout, `docker compose up --build -d` includes **SearXNG**. Open **Library → Discover** (`/library/discover`) and sign in with your [Prism3D profile](https://prism3d.app/docs/help/first-sign-in/). Built-in search needs neither a personal API key nor a community account. **Require sign-in** can stay off for the rest of the workshop.

1. For built-in search, first choose engines in **Settings → Library → Search providers → SearXNG**. The selection is private to your profile. Saving it does not restart anything, and testing the connection uses only those engines. If a deployment change removes a selected engine, update the selection before searching again.
2. Choose one search provider. **Search in** starts with MakerWorld, Printables, Thingiverse, MyMiniFactory and Snapmaker Space selected unless your operator has replaced the default list. Deselect sites to narrow the search. To include other public model sites, add their domains in **Settings → Library → Discover communities**. These additions are private to your profile.
3. Enter a query and press **Search**. Changing provider keeps your query and sites without sending anything. The results still identify the provider that returned them. There is no automatic fallback.
4. Results fill the shortest available column on wide screens and stack in search order on phones. **Load more** requests another page from the original provider where supported. If your saved engine selection changed, start a fresh search instead of mixing pages. The count is the number of distinct results loaded, not an estimate of all matching models. If a page fails, retry without losing earlier results. To avoid spending credits on repeated pages, Discover stops when every listing on a nonempty page is already displayed. If filtering removes the entire page and no engine failed, you can still continue when the provider offers another page.
5. Select a model to see the available pictures and longer excerpt. Opening the preview does not read the listing. **Open on site** opens it separately. **Save a link only** keeps a private reference in My Designs. [Import this model](projects-library.md#import-a-model) lets you review completed files or a ZIP after downloading them yourself. Transfer starts with **Save to Library**.

**Set a default provider:** Under **Settings → Library → Search providers → Default for Discover**, choose a configured provider for your profile. Every new Discover visit starts with that provider. **No default** starts with the first usable provider. Changing the picker on Discover lasts only for that visit. Neither changing the picker nor saving a preference submits a search.

If your saved default needs setup, Discover keeps the choice and gives you a link to Settings. It won’t send your query to another provider unless you select that provider and press **Search**. If your default is temporarily down or rate-limited, try again instead of changing the preference.

**Privacy:** SearXNG is private to the Compose stack, not offline. It sends submitted queries and site filters only to the engines in your saved selection. A hosted provider receives your query and site filters instead when selected. Your browser loads trusted previews from Brave's image proxy; results without a trusted picture still show the title and available text. Prism3D doesn't save search history or run a separate image search. A saved import can retain the selected title, short excerpt and preview URL as fallbacks for missing 3MF details, not the whole gallery.

**If built-in search isn’t responding:** A healthy SearXNG container can still have upstream engines refuse or rate-limit a request. Discover keeps usable partial results, but offers a retry or a provider switch if an engine failed and the page has no usable matches. Wait before retrying a throttled search, or explicitly select a configured hosted provider.

Operators can inspect SearXNG's in-memory engine errors on the private socket:

```sh
docker compose exec -T projects curl --unix-socket /run/project-search/searxng.sock \
  --fail --silent --show-error http://localhost/stats/errors
```

These statistics reset when SearXNG restarts. The endpoint is not exposed through Prism3D's web proxy, the OpenMetrics exporter is disabled, and Compose does not retain SearXNG logs. Error details can include upstream request information; review them before sharing.

## Make more SearXNG engines available

The bundled catalog makes DuckDuckGo and Mwmbl available for people to select; neither is queried by default. To offer a different catalog, copy the bundled `searxng.template.yml` to an operator-owned file and set its `use_default_settings.engines.keep_only` list and `engines` entries using [SearXNG's engine settings](https://docs.searxng.org/admin/settings/settings_engines.html). Every loaded engine must have `disabled: true`, not `inactive: true`: this lets Prism3D select it explicitly without enabling automatic category searches. Keep the `categories` preference unlocked and JSON responses enabled. Preserve the server settings in the template, including the placeholder secret that the image replaces on startup. Keep customized settings containing any upstream credentials out of version control.

Set `SEARXNG_SETTINGS_TEMPLATE` to the absolute path of the file in the deployment's Compose environment. Recreate only SearXNG to load it:

```sh
docker compose up -d --no-deps --force-recreate searxng
```

Unset `SEARXNG_SETTINGS_TEMPLATE` and recreate SearXNG again to restore the bundled configuration. This changes neither the socket-only connection to SearXNG nor any saved hosted search key.

## Run without SearXNG

To omit built-in search, use a current Docker Compose v2 with `!reset` support:

```sh
docker compose -f compose.yaml -f deploy/compose/no-searxng.yaml up --build -d
```

Keep both `-f` arguments on subsequent commands. Include any other override files explicitly. If retiring an existing instance, first stop and remove just that disposable service with `docker compose rm -sf searxng`. The override also tells Projects not to offer SearXNG. Simply stopping the container leaves it listed as installed but unavailable. Projects starts independently; if search fails, check `docker compose ps searxng`, retry or explicitly select a different configured provider.

Without SearXNG, each person needs **one** working hosted connection for Discover. Saved projects and manual imports remain available without search.

## Connect hosted search providers

The workshop operator sets `PROJECT_DISCOVER_KEY` to protect saved API keys. It is never sent to the search provider. Without it you cannot save or use personal API keys; built-in search still works.

If your workshop already has a `PROJECT_DISCOVER_KEY`, keep using that secret. Otherwise, create one once and save it outside the repository:

```sh
(
  set -euC
  umask 077
  key_dir="$HOME/.config/prism3d"
  mkdir -p "$key_dir"
  if [ ! -e "$key_dir/discover.key" ]; then
    openssl rand -base64 32 > "$key_dir/discover.key"
  fi
)
```

Keep a secure copy separate from the database backup. Changing the encryption key makes saved API keys unreadable until each person enters their key again. In a new shell, load the same secret before running Compose:

```sh
export PROJECT_DISCOVER_KEY="$(cat "$HOME/.config/prism3d/discover.key")"
docker compose up --build -d
```

If Projects is already running and all you changed is the encryption key, load it as above, then run `docker compose up -d --no-deps --wait projects` instead. It applies the new configuration without restarting Prism3D.

If `/library/discover` returns **404 after an upgrade**, check that `docker compose ps projects` shows the service running. If your bundled Caddy proxy was already running before the upgrade, recreate just the proxy to load the current routes: `docker compose up -d --no-deps --force-recreate proxy`. The workshop address is briefly unavailable while Caddy restarts.

In **Settings → Library → Search providers**, add a connection with your own [Brave Search](https://api-dashboard.search.brave.com/documentation/quickstart) or [Tavily](https://app.tavily.com/) API key, **not** `PROJECT_DISCOVER_KEY`. **Test and save** checks it before replacing anything. Each provider can be tested, changed and removed separately. Tests, searches and additional pages can consume credits. Check your provider's plan and terms.

**Manage** shows the saved connection without revealing its key. Tests and searches update that provider’s status. Hitting a request limit doesn’t mark the connection as broken. Use **Edit connection → Replace key** to enter a new key. A failed replacement leaves your previous connection in place. If another session changes the connection during a removal, review the new connection before confirming again.

Tavily Basic returns at most 20 candidates in one request. Brave supports up to ten pages of 20 candidates. Filtering and duplicate removal can reduce those numbers. [Serper](https://serper.dev/terms) is a business-to-business service, disabled by default. Only eligible deployments should set `PROJECT_SERPER_ENABLED=true` before bringing up Projects. Discover uses the first organic results page only for Serper; it does not assume additional pages or charges.

## Community accounts

Open **Settings → General → Connected accounts** or follow the shortcut from **Settings → Library**. Connections are optional and private to your Prism3D profile. They do not change public search, model previews, **Open on site** or the file handoff. A search key isn't a community login. Never enter a community password, verification code, cookie or access token in Prism3D.

**Prusa Connect (experimental).** Sign in to your Prism3D profile and choose **Connect** next to **Prusa Connect** in the **Connected accounts** card. No cloud API key or extra Compose configuration is needed.

Choose a connection name, then continue to Prusa to sign in. Return in the same browser and Prism3D profile within ten minutes. You can connect more than one account under different names.

After sign-in Prism3D looks for printers on that connection. Choose **Review printers** or **Not now**. You can also choose **Check for new printers** later, or start from **Add printer → Prusa Connect**. A failed lookup does not undo sign-in or affect Printables.

Select the printers you want and test them. Retry failures or continue with only the printers that passed. Check the names, locations and count before you confirm. Nothing is added automatically. Each printer is added for your profile, not everyone in the workshop.

On **Printers**, Prusa Connect printers appear alongside local printers in the same counts, filters, search and groups. Progress, time left and estimated finish are from the **Last checked** time, not a live feed. Choose **Refresh** to check again. While the fleet is visible, Prism3D also checks the cloud when needed: about every 30 seconds while printing, a minute when paused or needing attention, five minutes when idle and ten minutes when offline. Outages and rate limits can delay checks. Do not use these readings as a safety alarm.

In **Cards** or **Compact**, expand the details to see the connection and location, plus nozzle and bed temperatures, targets, nozzle diameter and firmware when Prusa reports them. These readings are for reference only. Cloud controls are not available.

Use the printer’s **…** menu to edit its name or location or remove it from your profile. These changes do not affect Prusa Connect, other profiles or shared PrusaLink printers. Removing a connected account removes its printers from your profile.

### Use PrusaLink and Prusa Connect together

For **Add local connection**, prefer an `https://` address with a trusted certificate. A bare address uses HTTP and requires PrusaLink Digest authentication. Digest keeps the raw key out of the request but does not encrypt traffic or verify the server. Use it only on a trusted network. If the printer only accepts an API key header, use HTTPS.

- **Already using Prusa Connect?** As the admin who owns the connection, choose **… → Edit printer → Add local connection**. Enter the printer address and PrusaLink API key, choose a model and enter a workshop name. Review who can see the local printer, check **Share this printer with the workshop**, then choose **Connect and share**. Workshop members see its shared details, address, status and jobs according to workshop permissions. Your Prusa account, private labels and private camera are not copied.
- **Already using PrusaLink?** Sign in to Prism3D, choose **… → Link Prusa Connect**, then test the printer on your account. Confirm **Link to** the matching workshop printer. You can also link a match during normal Prusa Connect enrollment.

Both connections must report the same verified hardware identity. Names, model and IP address are not proof. If identity cannot be verified, check the API key and firmware, refresh the cloud printer and retry. Do not create a second workshop printer.

The single card uses PrusaLink first. Prusa Connect can fill in missing temperatures and targets, print progress, time left, estimated finish, nozzle diameter and firmware. A local zero is a reading, not a gap. For example, a heater that PrusaLink reports as off stays off on the card.

Select **PrusaLink + Prusa Connect** under the printer name to see which readings come from each connection. The time is the last successful Connect sync on your local clock. **Last synced** means the card no longer uses that check for live readings. **Not synced yet** means there’s no successful check to show.

If PrusaLink stops answering, **Prusa Connect only** means monitoring is read-only. Your camera remains available. If neither connection has current readings, the card shows **Offline** and the most recent known sighting. Cloud monitoring does not send commands or create workshop job or filament records. When PrusaLink returns, local readings and controls return automatically. **Manage Prusa Connect → Unlink Prusa Connect** removes only your private binding and its camera. **Remove PrusaLink** removes the local connection for the workshop.

### Shared camera and snapshot URLs

As a workshop admin, use **Add printer** or **Printers → … → Edit printer** for a Moonraker, PrusaLink or Bambu printer. For Moonraker, choose **Custom URL** to replace a detected camera. Anyone who can view the printer can see this camera, including guests in an open workshop. Pictures can also appear as finish photos.

- **JPEG camera:** Enter an HTTP or HTTPS address in **Camera URL**. **Auto** recognizes `.jpg`, `.jpeg`, `/snapshot` and `?action=snapshot`. For other still-image addresses choose **Camera format → JPEG snapshots**. The camera view updates about once a second while watched. This is not live video.
- **Live video with a separate still:** Keep the live source and enter a JPEG address such as `http://camera.local/api/frame.jpeg?src=bench` in **Snapshot URL**. Prism3D uses it for stills and finish photos without opening the live stream. If it fails, Prism3D does not quietly take a photo from another source.
- **Changing a camera:** Leave saved address fields blank to keep them. Replacing the camera clears its old snapshot URL unless you enter a new one. **Forget the saved snapshot URL** removes just the separate address. On Moonraker, **Disabled** removes both.

Use an address reachable from the Prism3D server, not `localhost`. Manual camera addresses cannot use loopback, link-local or cloud metadata destinations. Enter the final address, not a redirect. For a protected JPEG, use HTTPS and include the camera's own credentials in its URL; Prism3D does not copy the printer key or live camera password to the separate URL.

### Test and rotate a shared camera

In **Add printer** or **Edit printer**, use **Test camera** to check a URL or selected USB device without saving. In **Edit printer** you can also check a camera the printer lists or the built-in camera on a saved Bambu connection. Use **Test snapshot** to check a separate still address independently. The result describes one frame: its original dimensions, JPEG size and how long the check took. It isn't a frame-rate measurement.

For a built-in Bambu camera, check the printer's power and network if it can't be reached. If the camera port refuses the connection, check **LAN Mode Liveview** on the printer and whether the network allows the displayed port. A refusal alone doesn't prove that Liveview is off. If the port opens but no picture arrives, check the LAN access code and try again. For a certificate error, verify the printer address and serial number.

**Camera rotation** turns the picture clockwise for everyone viewing that printer in Prism3D. Choose **0°**, **90°**, **180°** or **270°**, then save. **Camera default** follows Moonraker's rotation, or uses 0° if none is reported. An explicit **0°** overrides Moonraker; its horizontal and vertical flips still apply. The display setting doesn't change the camera, the downloaded JPEG or stored finish photos.

### Limit the frame rate for your profile

In **Settings → Printers → Cameras view**, set **Maximum frame rate** to **1, 2, 5, 10 or 15 fps**. Try **2 fps** when watching several printers over a slow connection. Choose **Original** (the default) for smooth video at the camera's usual rate.

The limit applies separately to each live feed in Cards, Compact, Cameras and the floating viewer. It doesn't change the printer, the connection from the camera to Prism3D, other people's views, or how often snapshot tiles refresh. A slow camera won't speed up.

For MJPEG and USB cameras, Prism3D sends the latest available picture. For RTSP and WebRTC, a limit shows only key frames, the pictures that can be displayed without earlier video frames. If the camera sends one key frame every two seconds, that's how often the picture updates even at a higher limit. Use **Original** to see the frames in between.

If a limited video feed goes 12 seconds without displaying a new picture, **Waiting for a new frame…** identifies the last picture. The next picture restores live status automatically. If Prism3D can't load your camera settings, you can still open a feed in Cards or Compact at the last known rate, or Original if no rate is available. Choose **Try again** to reload your settings.

### Check a build plate

As a workshop Admin, choose **Printers → … → Plate check** on a shared printer. Use a fixed [shared camera or snapshot URL](#shared-camera-and-snapshot-urls), the built-in Bambu camera or a [USB camera](#usb-cameras-on-the-prism3d-host). A separate snapshot URL takes priority. A discovered stream alone or a personal Prusa Connect camera cannot supply reference photos.

1. With the printer stopped, remove prints and debris, seat the plate and put the toolhead out of the way. Open **Calibration → Take new photo**.
2. Drag the numbered corners just inside the plate, or focus a corner and use the arrow keys. Avoid clips and moving parts. **Save area** changes the outline without adding a photo.
3. Inspect the whole plate in person and check that the picture shows it empty. Name the lighting condition, confirm the checkbox and choose **Add empty reference**. This saves both the photo and its outline. If the photo is too dark, washed out or featureless, adjust the light and retake it. Keep up to five references per printer. Use **View** to inspect a photo or **Remove** to delete it.
4. Before printing, choose **Check plate → Check now**. Compare **Current**, **Reference** and **Changes**. Orange highlights show differences inside the outline, not identified objects. Investigate any warning and check again after removing debris.

**Always inspect the bed in person.** Small, transparent or low-contrast objects can be missed. A frozen camera can repeat an old picture. If the view is dark, shifted or unavailable, restore the lighting and camera position and try again. Recalibrate after moving the camera or changing the plate. Changing the saved printer connection, camera, snapshot source or rotation can remove the calibration and its photos.

#### Automatic checks

Automatic checks are off by default. On a supported printer, save an empty reference and outline, then select **Check plate automatically before printing** under **Calibration**. Save or discard pending edits first. The choice applies to that printer, not just your profile. Removing its last reference or resetting calibration turns it off again.

- **Bambu:** When Prism3D sees a new print preparing at layer zero, it checks once. The printer has **already accepted the job**. Look for the advisory on the printer card during preparation. If the printer skips the preparation report or is already laying down filament, there may be no check. No warning is not proof of a clear bed. Stay clear of moving parts.
- **Snapmaker U1:** A fresh check accompanies the internal Production bed review of a verified transfer, before human confirmation. It does not intercept a print sent directly from a desktop slicer. There is no Production start screen yet.

Manual comparisons remain available. Neither kind of check clears a plate, authorizes a start, releases a queue, pauses a job or sends notifications.

### Record and edit timelapses

As a workshop Admin, open **Printers → Timelapses → Capture settings** or **Settings → Printers → Print history → Timelapse capture settings**. Recording is **Off** by default. Choose how to record each printer, then **Apply to new prints**. The change does not start a print or affect one already in progress.

- **Import Bambu video** copies a recording from a Bambu printer. Enable timelapse in your slicer before sending the print. The printer must have working local storage and allow FTPS with its LAN access code. Prism3D never deletes the original on the printer. If a recording can't be linked confidently, use **Review files** and choose the matching file, or leave it unlinked.
- **Layer capture** takes a fresh picture for each new layer Prism3D observes. It uses the separate snapshot URL first, then a configured shared camera or supported built-in camera. For a discovered Moonraker camera, configure a manual URL or a separate snapshot URL. Private Prusa Connect and Buddy3D feeds aren't used. Printers must report layer numbers; elapsed time, height and percentage aren't substitutes. Standard PrusaLink status does not supply them. Fast layers or an unavailable camera can leave gaps. Nothing moves the print head or bed for a photo.

Filter the gallery by printer, then choose **View print** to play a recording or **Download MP4**. Playback speed changes only your view. In **Edit timelapse**, choose a start and end, set the output speed and optionally add an MP3 or WAV up to 16 MiB. The music repeats to fit the video and has its own volume. Unmute the player to hear audio. **Render copy** keeps the original. **Replace original** asks for confirmation and only replaces the video after a successful render. You can leave the page or cancel a pending render in the gallery.

Recordings are private to workshop Admins, not published to OBS. They persist in the workshop database until deleted. Budget disk space for recordings and backups: the limit is 128 MiB per video, with up to 512 MiB or 10,000 intermediate pictures per print. Delete unwanted recordings in the gallery to reclaim storage. A failed encode may retain frames for retry. Non-Docker installations need `ffmpeg` (with `libx264` and AAC) and `ffprobe` on the printer service's `PATH`.

### Share a printer with OBS

As a workshop Admin, open **Settings → Printers → Streaming overlays**. Choose a shared printer, then select the details to show. **File name** is off by default. Enabling it shares the file name, not its folder. Personal Prusa Connect and Buddy3D cameras aren't available here.

1. Choose **Landscape** (1920 × 1080) or **Portrait** (1080 × 1920). Adjust the text size, artwork, gradient colors, backdrop opacity and Prism3D logo. **Show preview** starts the camera. To layer graphics over an existing video source instead, turn off **Include camera video**. The checkerboard represents transparency.
2. Choose **Create OBS link**, give it a recognizable label, select an expiry (1 hour, 24 hours, 30 days or 1 year), and check exactly what the link shares. Camera frame rate applies to this source, not to the printer or anyone else's view.
3. Select **Create link** and copy the URL before leaving the screen. In OBS, add a **Browser** source, paste the full URL including the part after `#`, and set its width and height to the chosen dimensions. OBS must be able to reach this Prism3D installation. Use HTTPS outside a trusted local network.

Treat the URL like a password. Anyone with it can see the selected information without signing in, including future jobs until it expires. Editing the builder doesn't change links already issued. To stop sharing or replace a lost link, open **Overlay tokens**, revoke the old link and create a new one. Revoking clears the output on the next check. Changing the saved printer connection or replacing the selected camera also invalidates affected links.

### USB cameras on the Prism3D host

Use a webcam connected to the **server**, not the phone or laptop displaying Prism3D. The default Compose stack has no camera devices. Choose one of the two optional setups below, not both. Keep any other Compose files your workshop normally uses in the command. Changing the printer service restarts monitoring, so do this between jobs.

**Try it without a webcam.** The [test-pattern overlay](../../e2e/camera-test.compose.yaml) supplies moving color bars from FFmpeg without opening a camera. This also works on a Mac running Linux containers:

```sh
docker compose -f compose.yaml -f e2e/camera-test.compose.yaml up -d --build prism3d
```

**Use a real USB webcam on Linux.** Connect a standard USB Video Class (UVC) camera to the Docker host. Find its primary capture device and substitute its actual name below. `stat -L` gets the device's group number, not the symlink owner's group.

```sh
ls -l /dev/v4l/by-id/*-video-index0
export USB_CAMERA_DEVICE=/dev/v4l/by-id/usb-EXAMPLE-video-index0
export USB_CAMERA_GID=$(stat -Lc '%g' "$USB_CAMERA_DEVICE")
docker compose -f compose.yaml -f deploy/compose/usb-camera.yaml up -d --build prism3d
```

The [USB overlay](../../deploy/compose/usb-camera.yaml) grants the non-root printer service access to that one device. For more cameras, map each additional capture device to a distinct `/dev/videoN` in the container and add its group if needed. Do not mount all of `/dev` or enable privileged mode. On macOS and Windows a webcam must first be available as a Linux video device in Docker's VM. Otherwise use a [network camera URL](#shared-camera-and-snapshot-urls).

**Choose the camera.** As an admin, open **Add printer** or **Printers → … → Edit printer** on a shared Moonraker, PrusaLink or Bambu printer. Choose **USB camera** and select a **USB device** (or **USB test pattern**). Save, then open the camera on the printer card. This replaces the printer's own camera. Anyone who can view the printer can see this feed and finish photos. A separate **Snapshot URL** overrides USB for stills and finish photos only.

**If a camera disappears**, Prism3D keeps your choice rather than showing a different camera. Reconnect it to the same port, check permissions and close other camera apps. If Linux assigned a new video number, recreate the printer container with the same device mapping, then use **Refresh** in the editor or **Try again** in the viewer. Moving to another port may require selecting the camera again. Identical cameras without unique serial numbers are distinguished by port; check the view after swapping hardware.

To stop using USB or the test pattern, first choose another source and save. For Moonraker you can also choose **Disabled**. Recreate the service without the camera overlay to remove device access.

### Prusa Connect snapshots

On a printer connected to your Prusa account, choose **View snapshot** to request the last picture uploaded to Prusa Connect. No camera IP is needed. If a linked PrusaLink printer has a camera configured, Prism3D hides the Connect picture and its controls, even while PrusaLink is offline.

The picture is private to your profile. Check its age: **Stale** means the picture is at least five minutes old. **Refresh snapshot** asks for the latest upload, not a new capture.

Choose **Close** to discard the picture. To turn off the option for a printer, open **… → Edit printer** (or **Manage Prusa Connect** on a linked printer), clear **Prusa Connect snapshots** and save. This does not change your local video feed or the camera's uploads to Prusa.

### Buddy3D camera

First [pair the camera with Wi-Fi using Prusa’s instructions](https://help.prusa3d.com/article/buddy3d-camera_821264). Find the **camera’s own IP address** in your router’s device list, not the printer’s address. Prism3D reads the camera directly over the local network, not through Prusa Connect. The camera must be reachable from the Prism3D server. Use a trusted network: local RTSP video is unencrypted.

On **Printers → … → Edit printer** (on a linked card, **Manage Prusa Connect** for private video or **Edit PrusaLink** for a shared camera):

- **Prusa Connect:** On the admin profile that owns the printer, enter the camera’s private IPv4 address in **Buddy3D camera IP** and save. Only that profile can view the feed. Leave the field blank to keep it, or choose **Forget camera** and save to disconnect it.
- **PrusaLink:** Enter `rtsp://192.168.1.72/live` in **Camera URL**, substituting the camera’s address. This camera is shared with workshop viewers.

Use the camera button on the card or switch to **Cameras**. Live video does not refresh the printer’s cloud status. If no video appears, check that local RTSP is enabled, the camera is sending H.264 and the address has not changed. Do not forward the camera’s port to the Internet.

**Snapmaker Space** is a built-in **Search in** filter for `space.snapmaker.com`. If your operator has replaced the default sites, you can add that domain under **Discover communities**. Use **Open on site** to sign in with your [existing Snapmaker account](https://wiki.snapmaker.com/en/snapmaker_space/FAQ_for_Snapmaker_Space), choose a print profile and download the 3MF. Return to Discover to import the file. Prism3D doesn't link the account or sync your saved models.

**MyMiniFactory** supports connecting and checking an account when the operator has registered the workshop. In **Connected accounts**, choose **Connect**, then sign in and review consent on MyMiniFactory. Return in the same browser, signed into the same Prism3D profile, within ten minutes. The provider handles any MFA. Only the latest attempt can finish. A failed replacement leaves the existing connection intact.

This first integration verifies the grant only. MyMiniFactory describes its `basic` permission broadly: it can include private data and acting on your behalf. Prism3D does not use it to read your library, change anything on the site, fetch pictures, or download files. Decline if you don't want to grant that permission. **Test connection** checks whether access is still active. A request limit or outage is not a revocation. When access expires, use **Reconnect**. Prism3D doesn't retain refresh tokens.

**Disconnect** removes local access and cancels any pending replacement. Imported models and other connections stay in place. MyMiniFactory's published web flow doesn't document a revocation endpoint. To withdraw the site's authorization as well, manage app access at MyMiniFactory or contact its support.

### Enable MyMiniFactory as an operator

1. [Register a web application](https://www.myminifactory.com/pages/for-developers) for your workshop. Set its exact callback to `<PRISM3D_PUBLIC_URL>/api/projects/community-accounts/myminifactory/callback`. Use your HTTPS workshop origin, or `http://localhost:8080` for local use if accepted by the provider. Use this same origin to open Settings. The callback is a browser redirect, not a reason to expose Projects publicly.
2. Supply `PROJECT_MYMINIFACTORY_CLIENT_ID` and `PROJECT_MYMINIFACTORY_CLIENT_SECRET` through the Projects server's deployment environment. Generate a **separate** `PROJECT_COMMUNITY_KEY` once (32 random bytes in standard base64, e.g. `openssl rand -base64 32` sent directly to your secret manager). Keep it stable, back it up securely outside the repository and do not reuse `PROJECT_DISCOVER_KEY`. Losing it requires reconnecting.
3. Recreate Projects with those variables and the same Compose files you normally use. Projects reads `PRISM3D_PUBLIC_URL` (default `http://localhost:8080`). For Tailscale or another HTTPS reverse proxy, set it to the exact public origin used for workshop sign-in. Keep request bodies, authorization headers and OAuth callback query strings out of proxy logs. Don't publish rendered Compose configuration containing secrets.

An incomplete registration disables connection attempts without disabling search. If a workshop removes the integration, people can still disconnect stored grants. For the other communities, sign in on the original site. See the [permission decisions](../../docs/development/community-accounts.md).

## Upgrading

Back up Postgres and the existing `PROJECT_DISCOVER_KEY` separately and stop older Projects instances before applying migration 19. Upgrade Projects and the Settings web app together. The migration keeps existing Brave credentials, connection health and custom communities and discards the retired Mojeek key. It does not revoke that key at its issuer. Do not downgrade against the upgraded database; restore the matching backup if you need to roll back.
