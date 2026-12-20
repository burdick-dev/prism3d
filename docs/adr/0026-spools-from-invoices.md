# Add spools from an invoice, an order email or a photo

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-18

## Context and Problem Statement

A person who buys filament has the details already: the seller's invoice PDF or order email lists each filament, colour, quantity and price, under an order number and date. Adding those spools one at a time retypes what the seller already wrote. How does the filament app turn a purchase document into spools?

Other spool apps differ. 3DFilamentProfiles reads Bambu Lab invoice PDFs in the browser with a parser for that layout. 3D Spool Tracker and Printfarm read invoice PDFs from a few named vendors. spoolman-skill has a language model read pasted order text and a deterministic tool check and add the result. SimplyPrint and Bambuddy import only other apps' exports. Bambu Handy has an open request for the feature.

## Decision Drivers

- A known vendor's document is read exactly, the same way every time, and testable against saved samples ([ADR 0005](0005-testing-trophy.md)).
- Reading a photo or an unknown vendor's document needs a language model, and that is the person's choice, not a requirement ([ADR 0027](0027-one-ai-provider.md)).
- People work in different orders: some add spools when they order, some when the box arrives. The app does not choose for them.
- Spools already record how they were bought: seller, order number, bought on, bought as, lot, and price with its currency. An import fills those, and adds no second purchase record.
- An invoice holds a name, an address and payment details. The app should not keep it.
- The import from other apps already previews, matches filaments, chooses places, and stores all or nothing ([#123](https://github.com/burdick-dev/prism3d/issues/123)).

## Considered Options

- Read a dropped file on the filament service: a parser for each eligible vendor, and an optional AI reader for the rest
- Parse in the browser, as 3DFilamentProfiles does
- AI reader only
- Fetch the order from a pasted order URL

## Decision Outcome

Chosen option: "Read a dropped file on the filament service: a parser for each eligible vendor, and an optional AI reader for the rest", because a known vendor is read exactly, anything else can still be read when the person has set up a provider, and both end in the same review.

**What goes in.** **Add from invoice** has one drop zone that also opens the file picker. It takes:
- an invoice PDF,
- an image, which on a phone includes taking a photo,
- an email saved as `.eml`, whose HTML body is read; a PDF invoice attached to it is read too when that vendor has a PDF parser.

It does not take pasted text, an order URL, or Outlook's `.msg`. Order pages need the person's store sign-in, which the server does not hold. The drop zone is the one Projects uses for a 3MF, made general: the label, the accepted types and the file check are its caller's.

**Who reads it.** The filament service reads the file. It tries the vendor parsers first. A parser recognises its vendor's PDF or email and reads it exactly. If none does, and the person has chosen a model for reading invoices ([ADR 0027](0027-one-ai-provider.md)), the page sends the file to `prism3d`, which holds the person's providers and asks that model for the same lines a parser gives. The page then gives what the model found to the filament service, which reviews it as it reviews a parsed file. When the preferred model fails, the page asks the backup the same way; when the preferred model reads the file and finds no purchase, the backup is not asked. Without one, the import says which vendors it reads and that a model chosen in Settings reads the rest. An image always needs a model. The public filament API ([ADR 0021](0021-public-filament-api.md)) does not take invoices. The review is for a person to check the matches and counts before anything is stored, and a script would skip that check and could spend the AI provider unwatched.

**Which vendors get a parser.** A vendor gets a parser when its real invoices and emails show a stable layout that names the filament well enough to match the catalog. Bambu Lab and Prusa are in, subject to real samples. A marketplace such as Amazon, whose lines are each seller's own product titles, is read by the AI reader; a parser may still read its order number, date and prices.

**What the file becomes.** Each line is one of:
- a filament matched to the catalog, by the maker's color code when the line has one and by its name when it does not, with a spool count of pack size × quantity;
- a filament the review could not match;
- a bundle, such as `Prusament ASA Color Bundle 5+1 FREE`, whose colors the line does not name;
- not filament, such as a nozzle or a build plate, shown greyed out and not added unless the person turns it back on.

A bundle becomes one row per spool, each with a color picker limited to the bundle's brand and material. The spool count comes from the name, such as 6 for `5+1`, 4 for `4-pack` or 3 for `x3`. When the name gives none, the review asks for the count before showing the rows. The person chooses each color now, or leaves a row empty and it is added as a spool whose filament is to be chosen. A store's page for the bundle might say what it holds; reading it is not decided here.

The person can change a match, a count, or a line's kind. A line that is still unmatched can be imported as spools whose filament is to be chosen, shown as such, and fixed from the spool's page. AMS matching skips such a spool until it has a filament.

Each spool gets the seller, the order number, the order date as bought on, and a price. The seller is the store the person shopped at, such as Prusa Research, even when the receipt names a merchant of record that sells for it, such as Global-e. The bought-on date is the invoice date when the file has no order date. The price is the line's total after the line's promotions and discounts, divided by its spools, in the invoice's currency, each spool rounded to the cent the same way, half up, so the spools may be a cent off the line's total. A bundle's free spools share its total evenly with the rest, because the free one was paid for in the bundle's price. A free gift line is priced 0, as a spool someone gave would be. Tax and shipping are left out.

**When.** The review asks whether the spools have arrived. If they have, the person chooses where they go, and may print labels, as with Add a spool. If not, the spools are added **On order**: they have no place, and they count in no stock, AMS matching, usage or drying until **Receive** gives them one. Receive asks where they go and offers labels.

**Repeats.** When spools from the same seller and order number already exist, the review says so once at the top, with when they were added. It adds every line still on, and skips nothing by itself.

**The file is not kept.** The service reads the file, answers the review, and keeps nothing of it once the import is stored or abandoned. No invoice is stored, logged, or sent anywhere but the provider of the person's chosen model, and then only when no parser reads it.

### Consequences

- Good, because a Bambu Lab or Prusa purchase becomes spools in a few clicks with no AI and no guesswork.
- Good, because a photo of a paper receipt, or an invoice from any vendor, still works for a person who has set up a provider.
- Good, because the purchase lands in fields spools already have, and the review is the one the import from other apps already has.
- Good, because a person can import on order or on arrival, and a later invoice for the same order is flagged, not silently doubled or dropped.
- Bad, because each parser follows its vendor's layout and breaks when the vendor changes it, until someone updates it from a new sample.
- Bad, because a spool can exist with no filament, and every place that matches spools by filament has to allow for it.
- Bad, because On order is a new spool state that stock counts, AMS matching, usage and drying all have to leave out.

### Confirmation

- Each parser's tests read saved sample invoices and emails, with personal details removed, and check every line, count and price. No test contacts a vendor.
- A test shows the AI reader is not called when a parser reads the file, and is not called at all without a provider.
- Tests show the price after a line discount, a multi-pack split into spools, a bundle's count read from its name or asked for, its total shared with its free spools, a non-filament line left out, an unmatched line imported with its filament to be chosen, an On order spool absent from stock and AMS matching, and the repeat warning.
- Review rejects storing or logging an invoice's content, a fetch of an order page, and a parser that needs the person's store sign-in.

## Pros and Cons of the Options

### Read a dropped file on the filament service, with parsers and an optional AI reader

- Good, because the parsers and the AI reader share one path, and the parsers are tested in Rust.
- Good, because AI is only used where no parser applies and the person chose it.
- Bad, because the invoice reaches the server, which is the person's own but is still another copy while the import runs.

### Parse in the browser, as 3DFilamentProfiles does

- Good, because a parsed invoice never leaves the device.
- Bad, because the AI reader runs on the server anyway, so there would be two paths.
- Bad, because the privacy it buys matters for a hosted service more than for a server the person runs.

### AI reader only

- Good, because there is one reader and no per-vendor code.
- Bad, because even a clean Bambu Lab invoice comes back as a guess to check, and nothing works without a provider.

### Fetch the order from a pasted order URL

- Good, because a link is easy to share from a phone.
- Bad, because order pages need the person's store sign-in, and storing it, or scraping around it, is ruled out as in [ADR 0024](0024-model-connectors.md).

## More Information

- [ADR 0027](0027-one-ai-provider.md) records the AI providers and the choice of model this uses.
- [ADR 0019](0019-physical-places.md) records places, which an On order spool does not have yet.
- A desk audit (December 2026), from storefront data rather than real invoices, found:
  - Bambu Lab's variant names carry the product line, colour, five-digit colour code, refill or spool, and weight, as in `PLA Basic - Jade White (10100) / Refill / 1kg`. Invoices are downloadable from order history.
  - Prusa emails a final invoice on shipment. A real US order (December 2026) came as a Global-e receipt PDF: Global-e is named as the seller, each line is a description such as `Prusament ASA Natural 800g (NFC)` with quantity, unit price and subtotal, and there is no SKU or color code. Bundles such as `Prusament ASA Color Bundle 5+1 FREE` do not name their colors.
  - Polymaker and SUNLU run on Shopify with structured variant SKUs, such as SUNLU's `DLZ-US-SL-PLA-BK-1KG`, and are likely candidates from their emails.
  - Elegoo runs on Shopify but most variants have no SKU, so colour and pack contents are hard to resolve.
  - eSUN and Creality are unclear, and Creality sends no invoice by default.
  - Amazon's lines are free-text titles with no colour code.
- A public product page, as opposed to an order page, could add spools of one product. That is a different feature, not decided here.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
