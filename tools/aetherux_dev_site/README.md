# aetherux.dev

The static site at `https://aetherux.dev`, published by GitHub Pages
(`.github/workflows/aetherux_dev_site.yml`). The files in this directory are
served as they are at the root; the workflow adds the AetherUX demo app under
`/apps/aetherux/` (below).

| File | Served at | What it does |
|---|---|---|
| `index.html` | `/` | The front door: the app stores, the repository, the docs |
| `privacy.html` | `/privacy` | Privacy policy, for the store listings (draft, see below) |
| `open.html` | `/open` | Fallback for open links when AetherUX is not installed |
| `.well-known/assetlinks.json` | `/.well-known/assetlinks.json` | Lets Android open `aetherux.dev/open` links in AetherUX (App Links) |
| `.well-known/apple-app-site-association` | `/.well-known/apple-app-site-association` | Lets iOS open them in AetherUX (Universal Links) |
| `.nojekyll` | | Stops Jekyll, which would drop the `.well-known` folder |
| `images/` | `/images/` | The logo (copied from `apps/aetherux/src/images/`) and the official Google Play and App Store badges; use them unmodified, per each store's badge guidelines |
| `robots.txt` | `/robots.txt` | Names the demo's sitemap; crawlers read only the root's `robots.txt` |
| (built) | `/apps/aetherux/` | The demo app: `bazel build //apps/aetherux:pages_dist` (see below) |
| (built) | `/404.html` | The demo's error page, which GitHub Pages serves for every missing path |

## The demo app

The workflow builds `//apps/aetherux:pages_dist` (`apps/aetherux/BUILD`): a
production build of `apps/aetherux` with `base_path` `/apps/aetherux` and the
`html` URL style, so every page links and shows its routes as
`/apps/aetherux/<route>.html`, the files GitHub Pages serves as they are
(`apps/aetherux/src/docs/production.md`, "Host under a sub-path"). It copies the
build to `/apps/aetherux/` and its `error.html` to `/404.html`, then checks that
no page links `/_aether/` outside the base path. It leaves out the static Aether
Studio (`_aether/studio`, `_aether/api`), which still loads its files from
`/_aether/` at the host's root and so can't run under a base path.

To check a build locally, assemble the same tree and serve it with any static
server that resolves `/dir/` to `dir/index.html`:

```
bazel build //apps/aetherux:pages_dist
mkdir -p /tmp/site/apps/aetherux
cp -r tools/aetherux_dev_site/. /tmp/site/
cp -rL bazel-bin/apps/aetherux/pages_dist/. /tmp/site/apps/aetherux/
python3 -m http.server -d /tmp/site 8000   # then open http://localhost:8000/apps/aetherux/
```

A static host can't run the app's server features: server actions (`POST`s
to `/resources/*.json`, which GitHub Pages answers with `405`; Lesson 16 shows
the error and keeps its optimistic edit), live updates and push notifications.

## Open links

A dev server's QR code can carry an open link:

```
https://aetherux.dev/open#url=<dev server URL>&t=<server id>
```

With AetherUX installed, the phone's camera opens it in the app and this site
never loads. Without it, `/open` offers the store, an "open it" button
(`aetherux://open?...`, for an installed app the link wasn't handed to), and the
web build.

Opening a link from inside AetherUX (the scanner or the URL field) needs none of
this site: the app unwraps it on the device (`unwrapOpenLink` in
`OriginSessions.kt` and `ContentView.swift`) and never contacts aetherux.dev.
The phone's camera needs the `.well-known` files, though.

The dev server's address rides in the `#` fragment, which browsers never send to
this server. No page here loads anything from another site or runs analytics;
keep it that way.

## Before the first deploy

1. Replace the placeholders. None of these values are secret: Android and iOS
   fetch these files publicly, and the same values can be read from any
   published build.
    -   `.well-known/assetlinks.json`: the SHA-256 fingerprint of the Play App
        Signing key (Play Console, App integrity) and, if you install builds
        signed with it, the upload key's. `dev.aetherux.app` is the harness's
        `applicationId`.
    -   `.well-known/apple-app-site-association`: the Apple Team ID
        (`TEAMID.dev.aetherux.app`).
    - `index.html` and `open.html`: the App Store ID in the App Store links.
2. Have `privacy.html` reviewed. If the apps are published under a Google
   developer account, the listings may need to link the Google Privacy Policy
   instead or as well.
3. In the GitHub repository settings: Pages, Source: GitHub Actions; custom
   domain `aetherux.dev`; Enforce HTTPS. At the DNS provider, point the apex
   `aetherux.dev` at GitHub Pages (its `A`/`AAAA` records). Serve the site from
   the apex, not `www`: the `.well-known` files must be fetched without a
   redirect.
4. On iOS, point the app target's `CODE_SIGN_ENTITLEMENTS` at the
   `AetherApp.entitlements` that `bin/aether prebuild` stages for a developer
   host (`applinks:aetherux.dev`), and enable Associated Domains on the App ID
   and its provisioning profile.

## Known GitHub Pages limits

- GitHub Pages can't set headers, so the extensionless AASA file is served as
  `application/octet-stream`. Apple's documentation asks for `application/json`;
  Apple's CDN accepts it in practice. Check what Apple actually reads (below)
  after each change. If it ever refuses the file, move the site to a host that
  sets headers (Cloudflare Pages, Netlify, Firebase Hosting); the files here
  work unchanged.
- `/open/` (with a slash) is a 404; links use `/open`.

## Checking a deploy

```
curl -sI https://aetherux.dev/.well-known/apple-app-site-association   # 200, no redirect
curl -s  https://aetherux.dev/.well-known/assetlinks.json
curl -s  https://app-site-association.cdn-apple.com/a/v1/aetherux.dev  # what iOS devices get
```

Google's [Statement List
tester](https://developers.google.com/digital-asset-links/tools/generator)
validates `assetlinks.json`. On a device, `adb shell pm get-app-links
dev.aetherux.app` shows whether Android verified the domain. Apple's CDN caches
for up to a day; while testing, an `applinks:aetherux.dev?mode=developer`
entitlement makes a development build fetch the file directly.

## Turning on open-link QR codes

The dev server prints the plain LAN URL by default (`AETHER_QR_FORMAT=lan`): the
in-app scanner opens it, and a camera opens the web build. Once the files above
are live:

```
AETHER_QR_FORMAT=app bin/aether dev
```

Then make `app` the default in `tools/dev_runner.py` (`qr_code_target`).

## Not handled yet

- Carrying an open link through a fresh install. On Android the Play Store link
  could pass it as an install `referrer` for the Play Install Referrer API. iOS
  has no equivalent, so `/open` offers to copy the link to paste into AetherUX's
  URL field.
