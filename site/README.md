# briskmic website and user guide

**English** · [Русский](README.ru.md)

The static website built with Astro 7 and the mdBook 0.5.4 book are assembled into a single `site/dist/` directory for GitHub Pages. Versions, release notes, and files come from public GitHub Releases (read via `gh api` at build time); the visitor's browser never calls the GitHub API.

> **Current publication state.** Repository: `leocallidus/briskmic` (public, `main` branch). GitHub Release `v0.1.0` was published by the `release.yml` workflow and contains four Linux packages, the signed `briskmic-0.1.0.apk`, and `SHA256SUMS`. The website and book are published by the `pages.yml` workflow on GitHub Pages: **https://leocallidus.github.io/briskmic/** and **https://leocallidus.github.io/briskmic/docs/**. Anonymous public checks and container checks of the published packages have passed; details are in [ACCEPTANCE.md](ACCEPTANCE.md).

## Layout

```text
site/
  README.md                     site build, publish, and rollback guide (English)
  README.ru.md                  site build, publish, and rollback guide (Russian)
  config/distribution.json      release source, download pause, Android client
  config/compatibility.json     guide edition, verified version, test stands
  public/brand/                 approved briskmic mark (from assets/brand)
  public/logos/                 local Arch, Debian, Ubuntu, Fedora marks and AppImage pictogram
  src/                          Astro components, pages, styles, lib modules
  scripts/                      build, book preparation, search, checks, preview, smoke
  tests/                        unit tests, synthetic fixtures, Playwright scenarios
  .generated/                   temporary build data (not published)
  dist/                         the only directory deployed to Pages
  evidence/                     anonymized verification evidence (outside dist)
  ASSETS.md                     registry of graphic asset origins and marks
  CONTENT-MAP.md                book chapter to source guide mapping
  ACCEPTANCE.md                 A01–A24 acceptance matrix with actual statuses
docs/book/                      mdBook book: book.toml, src/SUMMARY.md, chapters, theme
packaging/linux/                recipes for four Linux formats and isolated tests
.github/workflows/              release.yml (release), site-check.yml (PR), pages.yml (publish)
```

## Requirements and tool versions

- Node.js `>=22.23.4` (CI pins Node 24), npm, and `package-lock.json` in `site/`.
- mdBook `v0.5.4` — downloaded by `site/scripts/install-mdbook.sh` from a pinned URL with SHA-256 verification from `site/tools.lock.json`. There is no need to install mdBook manually; the binary is placed in `site/.tools/bin/` (ignored by Git).
- `gh` (GitHub CLI) with `gh api --paginate --slurp` support, `curl`, `python3` (only for `smoke-public.py`), `jq` — for production builds, publishing, and smoke checks.
- For browser tests: Playwright 1.66.1 and Chromium/Firefox/WebKit browsers (`playwright install ...`).
- For Linux packaging (separate from the website build): `makepkg`, `fakeroot`, `dpkg-deb`, `appimagetool`, `podman` (or `rpmbuild`) — see `packaging/linux/README.md`.

Pinned npm dependency versions: Astro `7.5.3`, TypeScript `6.0.3`, `@astrojs/check 0.9.12`, `@playwright/test 1.66.1`, `cheerio 1.2.0`, `tsx 4.23.16`. Tool checksums are in `site/tools.lock.json` and `site/package-lock.json`.

## Local run with synthetic data

From the project root (fixture mode needs no GitHub network access; there is no visible banner, but the build uses `origin: fixture`, `noindex`, and synthetic `example/briskmic-fixture` links, and `verify:production` always rejects it):

```bash
export SITE_ORIGIN="http://127.0.0.1:4173"
export SITE_BASE="/briskmic/"
npm --prefix site ci
npm --prefix site run check
npm --prefix site test
npm --prefix site run build:fixture
npm --prefix site run verify
npm --prefix site run test:e2e
```

- `npm --prefix site run check` — strict TypeScript (`tsc --noEmit`), `astro check`, validation of configuration, fixtures, book composition and keys, and absence of internal materials.
- `npm --prefix site test` — 24 offline unit tests on fixtures (F01–F16, safe Markdown, configuration, pagination).
- `npm --prefix site run build:fixture` — unified build: Astro → `site/dist/`, then mdBook into `site/dist/docs/`, then the search index, canonical/OG metadata for the book, and `sitemap.xml`.
- `npm --prefix site run verify` — verification of the whole `site/dist/` tree: required files, links and anchors, canonical URLs, absence of leaks/binaries/tokens, synchronization of the book with the catalog, `search-index.json`, and `sitemap.xml`.
- `npm --prefix site run test:e2e` — Playwright scenarios E01–E10 and additional checks; all three projects (`chromium`, `firefox`, `webkit`) by default. For one engine: `npm --prefix site run test:e2e -- --project=chromium`.
- `npm --prefix site run test:scenarios` — scenarios F13/F14/F15/E09: removing a version and file, updating a note without changing the tag, rejecting fixtures in `verify:production`, and a production build with paused downloads. Restores the fixture build at the end.
- `npm --prefix site run dev` — build the fixture site (if not built yet), verify it, and start the local preview.
- `npm --prefix site run preview` — static server for the already built `site/dist/` at `SITE_ORIGIN`/`SITE_BASE` (or values from `.generated/build-meta.json`), with a proper 404 and no SPA fallback.

To check the root path, repeat the build and tests with `SITE_BASE=/` (same `SITE_ORIGIN`). Both prefixes are tested in Chromium, Firefox, and WebKit.

### Demo mode and test-data isolation

- The fixture catalog is in `site/tests/fixtures/`; links point to `github.com/example/briskmic-fixture`, while sizes and SHA-256 digests are computed for deterministic synthetic bytes (`fixturePayload`). Downloads in E2E are intercepted by Playwright.
- `build-meta.json` records `mode: "fixture"` and `fixture: true`; `noindex, nofollow` is added to `<head>` (including the book); there is no visible demo banner.
- `npm --prefix site run verify:production` **always rejects** fixture builds, local `SITE_ORIGIN`, `example/briskmic-fixture`, test strings, and files outside the allowed set. Never publish a fixture build.

## Production build from GitHub Releases

```bash
export SITE_ORIGIN="https://leocallidus.github.io"
export SITE_BASE="/briskmic/"               # or "/" for a root website
export RELEASE_REPO="leocallidus/briskmic"  # already set in config/distribution.json
export GH_TOKEN="$(gh auth token)"          # only for the GitHub Releases read step
npm --prefix site run build
npm --prefix site run verify
npm --prefix site run verify:production
```

`SITE_ORIGIN`/`SITE_BASE` are required and validated: HTTPS only, origin without path/credentials/query, and base normalized to `/briskmic/` or `/` (no `//`, `..`, `?`, `#`). `RELEASE_REPO` is required unless `repository` is set in `config/distribution.json`; the build stops if the env value and configuration disagree.

Production build order:

1. `gh api --method GET --paginate --slurp repos/<repo>/releases?per_page=100` — all pages are collected; structure, unique `id`, and `draft`/`prerelease`/`published_at` are validated.
2. The highest stable tag matching `vMAJOR.MINOR.PATCH` or `MAJOR.MINOR.PATCH` is selected (numeric comparison; `-rc`, `-beta`, and `nightly` are excluded, as are drafts). A collision between two tags with the same normalized version stops the build. `pinnedVersion` in the configuration can explicitly pin a version.
3. All pages of `/releases/<id>/assets?per_page=100` are requested for the selected release. Names must match the `.pkg.tar.zst` / `.deb` / `.rpm` / `.AppImage` patterns; foreign extensions, `debug`, `src.rpm`, other architectures, and prefixes are rejected. Multiple matching revisions produce `ambiguous`.
4. `digest` (`sha256:...`) or a unique entry in `SHA256SUMS`/`<name>.sha256` (downloaded anonymously) provides the checksum; conflicts and malformed lines close the format.
5. Every ready file is downloaded **anonymously** with limits on redirects (5), time, and size; actual bytes and SHA-256 are computed. A 404/mismatch closes only that format (the reason is logged during the build); transient 5xx/429/timeouts are retried a limited number of times, then the build stops instead of publishing stale or incomplete data.
6. A single `.generated/catalog.json` snapshot is produced; the home page, changelog, version pages, book (commands and filenames), and sitemap are built from it. The browser receives no tokens and makes no API calls.

### Pausing downloads (`offline`)

- Enable with `"downloadsPaused": true` in `config/distribution.json` (or `SITE_DOWNLOADS_PAUSED=1` for a one-off run).
- The build does not call the API or read releases; it writes `origin: "offline"`, all four formats in the `paused` state, and an empty changelog. The home page shows “Загрузки приостановлены”, the changelog shows “История выпусков временно недоступна”, and the book has no direct download commands or file links.
- `verify:production` accepts `offline` only when `paused: true` and there are no `ready` packages.
- After removing the pause, run a fresh production build with API access; no cache is used.

### API errors and incomplete data

- A valid empty releases array is a normal “Публичных выпусков пока нет” page with four explanations, the book, and the changelog.
- 5xx/timeout/429 — a limited retry with delay, then a build error (the last successful static site on Pages remains because no artifact is uploaded).
- 401/403/404/corrupt JSON/invalid schema — an explicit error with a code, never substituted with an empty list.
- One revoked or failed file closes only its own format; the remaining formats are published after verification.

## Publishing via GitHub CLI (`gh`)

Publishing affects an external repository and is performed only by the owner with confirmed permissions. Do not create a repository or guess `OWNER/REPO`.

### One-time Pages setup (if allowed)

```bash
export REPOSITORY="<confirmed OWNER/REPO>"
gh auth status --hostname github.com
gh repo view "$REPOSITORY" --json nameWithOwner,defaultBranchRef,visibility,url
BRANCH="$(gh repo view "$REPOSITORY" --json defaultBranchRef --jq '.defaultBranchRef.name')"
gh api --method GET "repos/$REPOSITORY/pages" --jq '{html_url,build_type,status,cname,public,source}'
```

- If the site does not exist and creation is allowed: `gh api --method POST "repos/$REPOSITORY/pages" -f build_type=workflow`.
- If the existing site uses `legacy` and the owner approved migration to Actions: `gh api --method PUT "repos/$REPOSITORY/pages" -f build_type=workflow`.
- If `build_type=workflow` is already configured, leave it as is. Do not change `cname`, HTTPS, or visibility; do not replace an existing site belonging to another project.
- In the `github-pages` environment settings, restrict deployments to the default branch (branch protection / environment rules).

### Running and monitoring

```bash
REQUEST_ID="site-$(date -u +%Y%m%dT%H%M%SZ)-$$-$RANDOM"
gh workflow run pages.yml --repo "$REPOSITORY" --ref "$BRANCH" --raw-field "request_id=$REQUEST_ID"
gh run list --repo "$REPOSITORY" --workflow pages.yml --event workflow_dispatch --branch "$BRANCH" --limit 50 \
  --json databaseId,displayTitle
# find the run with displayTitle = "Pages · $REQUEST_ID", then:
gh run view "$RUN_ID" --repo "$REPOSITORY" --json url,displayTitle,headBranch,headSha,status
gh run watch "$RUN_ID" --repo "$REPOSITORY" --exit-status
gh run view "$RUN_ID" --repo "$REPOSITORY" --json url,conclusion,headSha,jobs
```

Workflow `pages.yml`:

- `on.workflow_dispatch` with `request_id`, plus `push` on website/book/guides/brand/packaging paths for the default branch only (`github.ref == refs/heads/<default_branch>`).
- Top-level `permissions` are `contents: read`; the `build` job has `contents: read` and `pages: read`; `deploy` (environment `github-pages`) has only `pages: write` and `id-token: write`; `smoke` has `contents: read`.
- Actions are pinned to full version SHAs: checkout v7.0.1, setup-node v7.2.0, configure-pages v6.0.0, upload-pages-artifact v5.0.1, deploy-pages v5.0.1.
- `build` checks for `gh` and `--slurp`, takes `origin`/`base_path` from `configure-pages`, normalizes the base and matches it against `base_url`, installs mdBook, runs `ci → check → test → build → verify → test:e2e (on the built production static files) → verify:production`, and then uploads **only** `site/dist/`. `GH_TOKEN` is passed only to the `build` step; browser tests run without it.
- `deploy` publishes the artifact from the same run; `smoke` anonymously checks HTTPS routes, 404, book content, the search index, and (when files are published) downloads every available file, verifying its name, size, and SHA-256 against the HTML.
- `site-check.yml` runs on `pull_request` and `workflow_dispatch` with `contents: read`, no secrets, and no deployment; it checks both `/briskmic/` and `/` bases, all three engines, and removal/pause/fixture-guard scenarios.

### Releasing the next version

1. Build packages from the same source state with `Cargo.lock`: `packaging/linux/build-packages.sh` (see `packaging/linux/README.md`). Do not overwrite historical files in `dist/`.
2. Publish a **stable** GitHub Release tagged `vX.Y.Z` (or `X.Y.Z`) with files named:
   - `briskmic-X.Y.Z-1-x86_64.pkg.tar.zst`
   - `briskmic-X.Y.Z-1_amd64.deb`
   - `briskmic-X.Y.Z-1.x86_64.rpm`
   - `briskmic-X.Y.Z-x86_64.AppImage`
   Notes follow the template from `WEBSITE-IMPLEMENTATION.md` §9.2 (first «Перед обновлением», then «Добавлено/Изменено/Исправлено/Известные ограничения»). Duplicate the release notes in Russian and English using the `**Русский**` and `**English**` sections. Do not add `debug`, `unsigned`, `src.rpm`, archives, or unrelated files. GitHub provides `digest` (`sha256:...`); if it is missing, attach `SHA256SUMS`.
3. Run `pages.yml` via `gh` (see above). Verify that the `build`, `deploy`, and `smoke` jobs were not skipped, and open the public URL without authentication.
4. To change only notes/fix a typo or withdraw a file, run `pages.yml` again after editing the release; an optional daily scheduled run can be added to `pages.yml` if needed.
5. Android client: `config/distribution.json → android` points to the confirmed signed APK from `v0.1.0` (`status: available`, `verified: true`, HTTPS `url`, `source`). The validator rejects `debug`/`unsigned`/`test` in the URL or source; when `downloadsPaused` is enabled, the APK link is hidden automatically. For a new version, update the URL only after publishing the signed APK in a GitHub Release.

### Rollback and recovery

1. Find the latest successful `pages.yml` run and its `headSha`.
2. If the problem is in a release asset, first fix or withdraw the resource at the source (GitHub Release) or enable `downloadsPaused: true` and rebuild the reference version; do not wait for cache expiry.
3. If the problem is in website/book code, make a normal revert in the default branch (do not rewrite history), rebuild with the current release state, run `pages.yml` via `gh`, and verify with `smoke`.
4. Record the cause, affected versions, recovery time, and re-verification. Rolling back the website does not roll back installed applications and is not an instruction to downgrade the application.

## mdBook book

- Sources: `docs/book/book.toml`, `docs/book/src/SUMMARY.md` and 25 chapters, and `docs/book/theme/` (`index.hbs`, `briskmic.css`, `search.js`). During build, the book is copied to `site/.generated/book/`; sources are not modified.
- The stock Elasticlunr search is disabled (`[output.html.search] enable = false`) because the tested version skips Cyrillic. The local index `docs/search-index.json` is generated from the built pages and loaded only when search is opened; the algorithm and threshold are described in `WEBSITE-IMPLEMENTATION.md` §10.7 and tested by `search.spec.ts` (including «микрофон», «модем», «диагностика», «PipeWire», «AppImage», «ADB», case, `ё`, hyphens, prefixes, load errors, Escape, and focus restoration).
- Every chapter automatically gets bottom navigation: «К загрузкам» (for format chapters — to its own `#arch/#deb/#rpm/#appimage` anchor), «На сайт briskmic», and «Оглавление»; the header also has «К загрузкам» and «На сайт briskmic». The edition number and the line «Проверено для briskmic …» are visible below the content of every chapter.
- Placeholders such as `{{pkg.deb.install_block}}`, `{{pkg.deb.sha256}}`, `{{release_status}}`, `{{android_status_block}}`, and `{{compat_checks_table}}` are substituted by `site/scripts/lib/book.ts` from the single snapshot and `config/compatibility.json`. For an unavailable format, an explanation is shown instead of commands; with `downloadsPaused`, a pause message is shown. An unknown token stops the build. The full token list is in `buildBookTokens` (`site/scripts/lib/book.ts`).
- Inner chapter links are written relative to the source chapter with a `.md` extension; links to the website (downloads, changelog, home) go through `{{base}}`.
- The theme uses the briskmic palette, system fonts, Russian button labels, light/dark themes (`light`/`coal`), no-JS access to the table of contents via `toc.html`, and the standard `print.html` with `noindex`.
- To update the guide edition: edit the text, then update `guideEdition`/`guideDate` (and optionally `verifiedAppVersion`) in `config/compatibility.json`; run `npm --prefix site run check` and check the book routes with tests.

## Localization

UI keys live in `site/src/lib/i18n.ts` (`MESSAGES.ru`, `MESSAGES.en`, `ACTIVE_LOCALES = ['ru']`, `SHOW_LANGUAGE_SWITCH = false`). An English book can be added as a separate build after translation; until then the language switcher is hidden. The book language is set to `language = "ru"`.

## Assets, evidence and acceptance

- [DESIGN.md](DESIGN.md) — details of WEB-1–WEB-5, 390/1366 text layouts, keyboard, themes, reduced motion, edge cases, audio motion, routes for `/` and `/briskmic/`, `Catalog` structure, and version rules.
- [ASSETS.md](ASSETS.md) — registry of marks, logos, fonts, licenses/terms, acquisition dates, transformations, and sizes.
- [CONTENT-MAP.md](CONTENT-MAP.md) — editorial table “guide section → chapter → source → verified version”.
- [ACCEPTANCE.md](ACCEPTANCE.md) — A01–A24 matrix, environment, commands, evidence links, and exact external conditions for open rows.
- `site/evidence/` — anonymized screenshots and logs (outside `site/dist/`).

## Current state and external items

1. The `leocallidus/briskmic` repository is public, the branch is `main`, Pages is configured with `build_type=workflow`; the website and book are deployed and checked anonymously.
2. Release `v0.1.0` was created by `release.yml`: four Linux packages, the signed APK (`CN=briskmic`, certificate SHA-256 `31a2ff5b…`), and `SHA256SUMS`.
3. For the next version: bump the version in `Cargo.toml`, add `.github/release-notes/v<version>.md` with Russian and English text, run `release.yml`, update the Android URL in `config/distribution.json`, and run `pages.yml` (or wait for the push-triggered run).
4. The application has been personally verified by the owner and works as expected; automated checks and container tests confirm the build, installation, and launch.
5. The Android signing key is stored outside the repository (`~/.config/briskmic/release.keystore`) and in GitHub Actions secrets; the password and keystore never enter Git.

The local preview at `http://127.0.0.1:4173/briskmic/` is only a local copy; the public version is at `https://leocallidus.github.io/briskmic/`.
