# Lynn 0.2.0 — character icon, website, and AppImage catalog

Part of the [0.2.x roadmap](harness-0.2.md) and the v0.2.0 [release criteria](harness-0.2-validation.md).

## Character icon

Use the actual bundled Lynn model as the source for her new app icon. Render a close-up of her face and shoulders with recognizable hair, cat ears, and her sailor uniform. Keep her current character design and plum palette. Frame the ears fully, give the silhouette enough contrast for light and dark desktops, and check the eyes and face remain clear at tray size.

The bundled model's existing [avatar credits](../src/assets/README.md) record its source and CC0 declaration. Keep the generated icon associated with those credits and record the reproducible rendering/export procedure.

- Create a high-resolution master PNG with transparent outer corners and export suitable Windows ICO sizes, including 16, 24, 32, 48, 64, 128, and 256 pixels.
- Export PNG sizes for the Linux launcher, AppImage, tray, and catalog. Inspect the 16-, 32-, and 64-pixel renders independently.
- Replace the 64-pixel placeholder assets at [icon.png](../src-tauri/icons/icon.png) and [icon.ico](../src-tauri/icons/icon.ico). Configure the Tauri bundle, default window/tray icon, Windows NSIS installer and uninstaller icon, and Linux AppImage from the same character artwork.
- Keep the application identifier and package names stable for existing users. Confirm the installed app, installer, uninstaller, Start menu shortcut, taskbar, tray, and Linux .DirIcon resolve to the new artwork.
- Update the [distribution workflow](../.github/workflows/windows.yml) to verify new icon resources in both Windows setups and the extracted AppImage. Check native Windows and Linux appearance at ordinary desktop scaling. Exercise installation and upgrade from v0.1.25 because operating systems can cache icons.

The portrait source is [scripts/icon-render.html](../scripts/icon-render.html). Start Vite and open this page in a 1024×1024 browser viewport with transparent screenshot background. Export the master to `src-tauri/icons/lynn-master.png` and derive all PNG and ICO sizes using Pillow Lanczos resampling.

## Public website

Use the same character artwork in the [Lynn website repository](https://github.com/REZ3X/lynn-site). Export the web icon from the desktop icon master and keep the avatar credit with both repositories.

- Replace the existing `public/media/icon.png` with the new Lynn portrait. Check the masthead wordmark at its displayed size on every page, including mobile layouts.
- Update the favicon declaration in `src/site.mjs` and the `/favicon.ico` fallback in `server.mjs` to serve the same new artwork. Provide an appropriate small image for browser tabs and verify its image type, dimensions, and contrast.
- Use a revisioned asset URL or version query for the new header icon and favicon so browsers fetch the updated artwork. Keep the fallback URL functional for browsers and saved bookmarks.
- Run the site's existing tests and production build, deploy the site update with the desktop release, and verify the rendered masthead and browser-tab icon on the live [Lynn website](https://lynn.rejaka.id/). Check both current and fresh browser sessions, and confirm the homepage and Releases page continue linking to the verified v0.2.0 downloads.

## AppImage catalog discovery

The [catalog entry](https://appimage.github.io/lynn-desktop/) was created through [AppImage catalog PR #13951](https://github.com/AppImage/appimage.github.io/pull/13951). The PR was opened and merged on December 18, 2026 after the catalog's automatic repository discovery workflow found Lynn v0.1.24. Its [data entry](https://github.com/AppImage/appimage.github.io/blob/master/data/lynn-desktop) points to the Lynn desktop repository, allowing the catalog tester to select a newer released AppImage.

The [generated app entry](https://github.com/AppImage/appimage.github.io/blob/master/apps/lynn-desktop.md) contains the old 64-pixel icon and a desktop entry with an empty category and no Comment. It has no application description or AppStream details. The catalog extracts these from the AppImage. The signature cell showing a runner directory and GPG errors comes from the catalog's embedded AppImage signature inspection. Lynn's Tauri updater signatures are separate release assets. [Catalog extraction source](https://github.com/AppImage/appimage.github.io/blob/master/code/worker.sh)

## Release metadata

Populate metadata in the build so the published AppImage carries it to catalogs and desktop launchers.

Proposed short description — **An animated AI desktop companion for Windows and Linux.**

Proposed full description — Lynn is an open-source desktop companion who wanders, reacts, chats, and helps complete tasks across approved applications and browser tabs. She can plan steps, use desktop and browser tools, and verify results. Her avatar preview and local chat history are available offline. AI chat and first-time sign-in require an internet connection.

Review the wording against verified v0.2.0 capabilities before publishing. Add an accurate category and MIT project license, and make the existing project description consistent with cross-platform support.

1. Set the Tauri bundle's short and long description and appropriate category in [tauri.conf.json](../src-tauri/tauri.conf.json). Verify the generated Linux desktop entry contains Name, Icon, Categories, and the short description in Comment.
2. Add one valid AppStream desktop-application metadata file under `usr/share/metainfo/` in the AppImage. Use the application's existing identifier, match the actual packaged desktop filename, include summary, full description, metadata and project licenses, homepage and issue tracker, and release information. Use a filename accepted by the catalog's current full-description extraction path or verify that the catalog imports the modern metainfo file. The desktop Comment also provides catalog summary fallback.
3. Include a representative, publicly hosted screenshot from a clean demo session of the v0.2.0 app. The screenshot can show Lynn alongside her new task interface with fixture data.
4. Include the metadata via Tauri's Linux AppImage file configuration and confirm it survives bundling. Validate the extracted XML with `appstreamcli validate --no-net` and the desktop entry with `desktop-file-validate`. Verify the root .DirIcon and referenced icon files match the new master.

References — [Tauri AppImage configuration](https://v2.tauri.app/reference/config/#appimageconfig), [AppImage AppStream metadata guide](https://docs.appimage.org/packaging-guide/optional/appstream.html), and [catalog metadata guide](https://appimage.github.io/code/appstream-help).

## Catalog refresh after publishing v0.2.0

1. Publish the verified v0.2.0 signed AppImage alongside the two Windows installers, checksums, and updater signature files. Check the artifact contains the new icon and metadata before requesting the catalog refresh.
2. Check the original [catalog PR #13951](https://github.com/AppImage/appimage.github.io/pull/13951) for any newer retest PR. From the upstream project account, comment `/retest` on the latest applicable PR after the new AppImage is public. The catalog's [Retest workflow](https://github.com/AppImage/appimage.github.io/blob/master/.github/workflows/retest.yml) opens a refresh PR when the previous PR is merged. Track and resolve any test findings.
3. Verify the generated [catalog entry](https://appimage.github.io/lynn-desktop/), downloadable release link, screenshot, visible summary and description, and icon against the published v0.2.0 package. Check the catalog listing's generated data and public page after deployment.
4. Record the refresh PR, status, and verification evidence in the release record. Catalog publication is an upstream process, so track the post-release refresh until the public listing reflects the new artwork and metadata.

Preserve the AppImage's offline startup and the existing Tauri signed update flow through these packaging changes.

## Catalog screenshot refresh for v0.2.1

The live AppImageHub listing uses the default screenshot URL from Lynn's packaged AppStream metadata. The current `/media/previews/lynn-tasks.png` is a close-up of the task card, which serves the website guide. The catalog needs a representative desktop screenshot that shows the companion experience. [Catalog screenshot selection](https://github.com/AppImage/appimage.github.io/blob/master/code/worker.sh#L868-L877)

1. Capture a wide, readable screenshot from the actual v0.2.1 Linux app in a clean desktop session. Show Lynn's full animated character beside her chat or task interface, with a relevant application visible in the background. Use a controlled demonstration and remove private content, credentials, and test artifacts from the scene.
2. Publish a separate, versioned image in the website repository, such as `/media/previews/lynn-desktop-v0.2.1.png`. Use a consistent product caption and verify the public URL before packaging.
3. Set that URL and caption as the default screenshot in `src-tauri/linux/app.lynn.desktop.appdata.xml` and update the release metadata for v0.2.1. Validate the extracted metadata and image URL during release preparation.
4. After publication, request `/retest` on the latest applicable AppImageHub PR. Verify the generated entry, the new screenshot, and the public catalog page after its upstream deployment. Record the refresh PR and any remaining deployment status.
