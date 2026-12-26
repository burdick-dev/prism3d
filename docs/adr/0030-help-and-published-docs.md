# Write help once, and show it in the app and on prism3d.app

- Status: proposed
- Deciders: coffeehorn
- Date: 2026-12-25

## Context and Problem Statement

Prism3D has no documentation for the person using it. The guides in `docs/guides/` are read on GitHub, and nothing explains a screen from the screen itself. The beta needs a product page, user docs and a developer site on `prism3d.app`, and the same user docs inside the app, where they describe the installed version and work without internet.

Who owns a help page, what may it contain, and how does one page reach both the app and the site without being written twice?

## Decision Drivers

- Help in the app must match the installed version and make no request outside the app.
- [No app imports another app's code, and the shell owns no screens](0008-frontend-composition.md#element-app-and-release). A release may leave an app out.
- A page must look the same in the app and on the site, which uses the app's colours, type and components.
- A setting links to help. Slicing will add hundreds of parameters that do the same, so a link must survive a page being moved or renamed.
- The site never sends a reader to a Markdown file on GitHub for content. Install commands, sample Compose files and release notes are on the page.
- An app builds alone and does not know which release it will ship in.

## Considered Options

- Each app owns its help pages; one converter turns them into HTML for the app's Help and for the site
- One central set of pages under `docs/`, rendered by a documentation generator, with the generator's output served by the app
- Documentation on the site only, with the app linking out
- Ship Markdown to the browser and render it there

## Decision Outcome

Chosen option: **each app owns its help pages, and one converter turns them into HTML for the app's Help and for the site**. Help follows the pattern Settings already uses: every release includes it, and each installed app contributes to it.

### Who owns what

| Content | Lives in | Shown |
| --- | --- | --- |
| Help pages for one app | `apps/<app>/help/` | In Help when the app is installed, and on the site |
| General help: running the workshop, sign-in, backups, upgrades | `apps/help/help/` | In every release's Help, and on the site |
| Product page, install guides, tutorials with video, release notes | `site/` | On the site only |
| Developer pages and the generated API reference | `site/` | On the site only |

Help is an app, `apps/help`. It owns the Help screen, the panel that shows a page beside another screen, and the general pages. Every release includes it, as every release includes Settings ([ADR 0006](0006-helm-and-compose.md)). It reads other apps' pages only through what their builds publish, never from their folders.

An install guide describes a release, which no app owns, and a person reading Help has already installed. So install guides are site pages, one per installable product. Running, backing up and upgrading are general help and are bundled.

Contributor guides, these records and the working contracts under `docs/development/` stay in the repository and are not published.

### A page

A page is a Markdown file with a short front matter block:

```markdown
---
id: filament.places
title: Places and holders
---
```

- `id` is the page's **help ID**: the app's manifest ID, a dot, and a kebab-case name. It is permanent. The file may be renamed or moved inside the app's help folder without changing it.
- `title` is the page's heading. The body starts below it.

The app's manifest gains `help`: the help IDs of its pages, in the order Help and the site list them. A page that is not listed, or a listed ID with no page, fails the build.

### What a page may contain

Only what both the app and the site can draw, and only what the [Help frames](../design/README.md#which-designs-to-use) show:

- headings, to the depth the frames draw;
- paragraphs, emphasis, strong text, inline code and line breaks;
- ordered and unordered lists;
- tables;
- fenced code blocks with a language;
- images from the page's own folder, with alternative text and a caption;
- note and warning callouts, written as `> [!NOTE]` and `> [!WARNING]`;
- links, as described below.

Nothing else. No raw HTML, no embedded video, no component of the site generator, no footnotes or task lists. A page that uses anything else fails the build, so the two renderings cannot drift apart.

### Links

A page never writes an address for another help page. It names the help ID:

```markdown
To add the printer itself, see [Connect a printer](help:printers.connect).
```

Where that link goes is decided when the page is shown, not when it is built, because an app's build does not know the release:

- On the site every app is listed, so the link goes to that page on the site.
- In Help, when the target's app is installed, it goes to that page in Help.
- In Help, when the target's app is not part of the release, it goes to that page on `prism3d.app`. Help marks it as opening in the browser and needing internet. The author does not write that marking, and writes the same sentence for every release.

Bundled help therefore never links to a page that is not there, and there is no "app not installed" screen. An address with no page shows one "page not found" screen.

A link to site-only material, such as a video or a full tutorial, uses `site:` and a path: `[Watch the walkthrough](site:tutorials/first-print)`. The site shows it in place. Help shows it as a link out with the same marking.

A page may link to another website with an ordinary address. It may not link to a file in this repository on GitHub for content; that content belongs on the page.

Help IDs are also what the app uses. A Settings card's "Learn more" names a help ID, never a path or an address.

### A setting's description and its longer entry

A setting has a **short description**: one or two plain sentences, shown in a tooltip from the setting's "?". It is part of the setting, written in the owning app beside the control. For slicer parameters it will come from the parameter definitions the app ships.

A setting may also have a **longer entry**: a help page, or a headed section of one, named as `filament.settings#low-stock`. The tooltip then ends with "Learn more", which opens the entry in the panel. A section is named by its heading. Rewording a heading that the app names fails the build, so the link is fixed in the same change, not broken silently.

### Help is not filtered

Every profile sees every page for the installed apps. Pages carry no permission. A page about a setting only an Admin can change says so in its text.

### One converter

One converter, shared by every app's build and by the site, reads a page, rejects what is not allowed, and writes HTML. Each app's build publishes its pages' HTML and an index of their IDs, titles and text. Help loads the installed apps' indexes through their manifests, the way the shell loads a published element, and searches only those. The browser receives no Markdown and no Markdown parser.

The site does not parse the pages itself. It lays out the converter's HTML with the app's styles from `shared/web`. This is the constraint the generator was checked against: a throwaway build read pages from two app folders through one converter, rejected a page containing raw HTML, built static pages under `/docs/`, indexed them for search, and resolved the same `help:` link to a site address on the site and to a link out for a Filament-only set of apps. Astro 7's default Markdown processor is no longer the `unified` one its plugin options target, which is the kind of change that would have altered the site's rendering but not the app's had the site parsed the pages.

### The site

- **Generator:** Astro, building static pages only, with Pagefind for search. It ships no client framework. The release's frontends stay Lit ([ADR 0008](0008-frontend-composition.md)); Astro is build tooling for the site and is not used in an app.
- **Addresses:** `prism3d.app/` is the product page, `/docs/` the user docs and `/developers/` the developer site. Paths, not subdomains.
- **Hosting:** Cloudflare Pages, where the domain is.
- **Publishing:** on every release, including prereleases, and not on each merge to `main`. There is one public copy and it is not versioned. Help in the app is the version-accurate copy.
- **Review:** `preview.prism3d.app` follows site changes on `main`, not pull requests. This separate [Access-protected build](../development/ci.md#private-development-preview) identifies its commit and date. It never receives release credentials. Access restricts the hosted preview, not the public repository.
- **API reference:** generated at build time from the OpenAPI descriptions of the [public filament API](0021-public-filament-api.md) and the [Spoolman-compatible API](0014-spoolman-compatible-api.md). None of it is written by hand.
- **Install guides:** the commands and the sample Compose file on the page are read from the release's own files when the site is built.
- **Screenshots:** captures of the running app, on the site and in Help. Never a design frame or a mock-up.

### Consequences

- Good, because a page is written once, beside the code it describes, and changes in the same pull request.
- Good, because Help in a Filament-only release shows only Filament's pages, with no per-release copy of the content.
- Good, because the allowed content is enforced in one place, so the app and the site cannot render a page differently.
- Good, because a setting keeps working when its help page is moved.
- Bad, because an author cannot use anything outside the allowed set, including on the site. Richer material has to be a site page.
- Bad, because the converter and the checks are ours to maintain.
- Bad, because the public docs can be ahead of an older installation. Help in the app is the answer for that installation.
- Bad, because the site adds Astro to the build tooling, though not to any app.

### Confirmation

CI fails when:

- a page uses content outside the allowed set;
- a `help:` link, a manifest's `help` entry, or a help ID or section named by an app has no page;
- a page exists that no manifest lists, or two pages share an ID;
- a page links to a file in this repository on GitHub.

Review rejects a help page under `docs/`, an address written in place of a help ID, Markdown parsed in the browser or by the site generator, a second copy of a page for the site, a permission on a page, an app reading another app's help folder, and Astro or any site component inside an app. It also rejects a site page that tells a reader to open a Markdown file on GitHub.

## Pros and Cons of the Options

### Each app owns its pages, with one converter

- Good, because it follows the manifest contract apps already have for Settings sections and published elements.
- Good, because both renderings start from the same HTML.
- Bad, because it is more to build than adopting a documentation generator whole.

### One central set under `docs/`, rendered by a generator

- Good, because a generator supplies navigation, search and a theme.
- Bad, because every release would bundle every app's pages, or need a filter that amounts to per-app ownership.
- Bad, because the generator's theme is not the app's look, and its output is a second site inside the app, not a screen in the shell.

### Site only

- Good, because there is nothing to bundle.
- Bad, because the docs cannot match an installed version without versioning the site, and help needs internet.

### Render Markdown in the browser

- Good, because apps would publish plain files.
- Bad, because the app ships a parser, the site still needs its own, and what is allowed is then checked in two places.

### Generators considered for the site

- **Astro** builds static pages from data we hand it and leaves the markup to us, so the app's styles apply unchanged.
- **Astro Starlight** and **VitePress** bring a documentation theme and their own Markdown pipeline. We would replace the first and bypass the second.
- **Material for MkDocs** is what the reference site uses. It adds a Python site build beside the Bun workspace and a theme to restyle.
- **A script of our own** would avoid a dependency, but routing, asset handling and search indexing are what Astro and Pagefind already do.

## More Information

- [#811](https://github.com/burdick-dev/prism3d/issues/811) is the epic. [#813](https://github.com/burdick-dev/prism3d/issues/813) builds Help, [#814](https://github.com/burdick-dev/prism3d/issues/814) the site, and [#816](https://github.com/burdick-dev/prism3d/issues/816) writes the pages.
- Look again when slicing arrives: the parameter reference and its short descriptions are to be generated from the parameter definitions, and the panel will sit beside a dense list.
- Translations and versioned public docs are not decided here.

## Amendments

Append only. Do not edit the sections above. An amendment quotes the sentence it changes, strikes that sentence here, and states the replacement. Leave "None." in place until the first amendment, then strike it.

None.
