# Design mandates

These are rules for how the workshop behaves. They are not a visual design. There is no color, type, or layout system until a screen exists to design.

## The screen

The first screen lets a signed-in person connect a printer and watch it. Prism3D tries the connection before saving the printer, so a bad address does not leave an empty card. The screen then shows that printer and the job it is running.

The Snapmaker speaks Moonraker: an address and a token. The Prusa does not. It speaks PrusaLink on the local network, and Prusa Connect when the cloud account is used. Bambu keeps its own address, serial, and access code. Each protocol arrives with its own connection, and the screen gains that connect form when support for that protocol exists.

The spool and power appear on this same screen when those parts exist. The screen does not embed or query the service telemetry store. A person debugging the process uses that store separately.

The workshop screen is one web frontend. Filament is another frontend on the same origin and the same sign-in, mounted by route. The slicer, when it exists, is a module-federation remote on that same origin. None of these is a separate site. WebAssembly is the slicer engine, not the page.

A finished job keeps the events worth remembering, such as started, paused, failed, finished, and filament used. It does not keep a temperature sample for every second.

## Starting a print

A person starts a print from a desktop slicer, which sends the job to the printer. Prism3D shows that print and offers the simple controls, such as lights. The screen is not the thing that has to originate the job.

An in-app slicer may also produce a file. It stores that file through Prism3D, and the service places the stored file on a print workflow. That path is not available on day one. The browser does not send the file straight to the printer.

## Filament

The catalog and the spool are different objects. The catalog is a local copy of the Open Filament Database: brand, material, color, temperatures, weights, a barcode when one exists, and a store link. The spool is the physical roll: what was paid, where it was bought, where it sits, and what remains.

A spool code opens that spool in Prism3D. A location code files the spool in that place. Scanning does not open another site.

A dryer is a place. Putting a spool there only changes where it sits. Drying is a separate entry: when, how hot, how long, and which spools were inside. A person can type that entry. An AMS writes the same kind of entry for the spools loaded in it, and a finished print reduces what remains. A live sale price is not part of this screen.

## Not on the screen yet

Virtual printers, Manyfold, MakerWorld, Printables, in-browser slicing, and tag placement are out until a later mandate adds them.
