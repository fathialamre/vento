# Changelog

All notable changes to Vento are listed here, newest first. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and Vento uses
[Semantic Versioning](https://semver.org/).

The What's new window reads this file. Every entry starts with the key of the
feature it belongs to, then a colon (`Wheel`, `Move`, `Pocket`, `Clipboard`,
`Copy from screen`, `Convert`, `Markup`, `PDF Pages`, `Archive`, `Info`, `Share`,
`Keep Awake`, `Updates`, `Settings`, `Welcome`); an entry with no known key
applies everywhere. An entry may end with where to find it, as a sentence
such as `Settings → About.` The Arabic text is in `CHANGELOG.ar.md`, with the
same versions and the same keys.

## [0.4.0] - 2026-12-14

### Summary
Vento gains Markup for drawing on pictures, and the island can follow you to every screen on a Mac with a notch and opens with a soft spring.

### Added
- Pocket: On a Mac with a notch screen, the island can follow the pointer to the screen you are on, or show on every screen. Settings → Island → Screens.
- Markup: The Markup action draws on a picture: arrows, boxes, circles, lines, numbered steps, text, and brushes in five kinds, with a colour wheel and an eyedropper. Blur turns an area into flat blocks that cannot be read back. Settings → Wheel.
- Markup: Put the picture on a soft background, with a new random one at every press. Save the result to the Pocket, or as a new PNG next to the original with Undo; the original is never changed.
- Markup: Open a screenshot in Markup with the pencil button beside Trash, on its card and in the Screenshots tab.
- Wheel: The wheel holds 12 actions, so to switch another on when 12 are showing, turn one off first. Settings → Wheel.

### Changed
- Pocket: The island opens with a soft spring: it widens, drops a little past its size and settles, then closes quickly. With reduced motion it opens and closes at once.
- Updates: Vento on the Mac is signed and notarized by Apple, so it opens with no warning at the first launch and after every update.
- Settings: Text that runs over several lines has more space between them.

### Fixed
- Pocket: With two screens of different sharpness, the island no longer grows from a corner when it moves to the other screen.

## [0.3.1] - 2026-11-05

### Summary
Vento comes to Ubuntu 24.04 and later (GNOME 46 to 50) as a package for x64 and ARM64, and PDF pages work on Linux.

### Added
- Pocket: On Linux, the virtual island on the top edge works on GNOME on Wayland too. Settings → Island.
- PDF Pages: PDF pages work on Linux too: merge files, reorder, rotate or delete pages, save, extract or split them, or turn them into images. Settings → Wheel.

## [0.3.0] - 2026-11-04

### Summary
Vento keeps itself up to date, speaks seven more languages, and gains Rename, PDF pages, Share, Screenshots, Keep Awake and a new island.

### Added
- Updates: Vento looks for a new version once a day and installs it with one click from the menu bar panel. Settings → About.
- Updates: After an update, a What's new window shows what changed, feature by feature.
- Pocket: On screens without a notch, the virtual island rests as a small glass pill on the top edge and opens when you push the pointer against the edge. Choose the Island or the Circle, its place, how see-through it rests and a shimmer. Settings → Island.
- Pocket: The island shows what a job is doing, with Cancel, then the result with one button such as Show or Undo. On a Mac with a notch, the notch island does the same.
- Pocket: The island has a tab each for the Pocket, the clipboard history and the screenshots.
- Wheel: The Rename action renames many files and folders at once with replace, add, number, case, extension and template rules, with every new name shown beside the old one before anything changes. Settings → Wheel.
- PDF Pages: Release one PDF or several to see every page: merge files, reorder, rotate or delete pages, then save a new PDF, extract or split pages, or turn them into images. Settings → Wheel.
- Share: Send what you drag with AirDrop, Mail, Messages and more, straight from the wheel. Settings → Wheel.
- Pocket: The island lists the last week of screenshots, and a card for each new one lets you drag it, copy it or its text, send it to the Pocket or move it to the Trash. Settings → Screenshots.
- Keep Awake: Keep the Mac awake for a few minutes, a few hours, until a time or until you stop it, from the menu bar panel; pick the times it offers and its default. Settings → Keep Awake.
- Pocket: The Pocket opens by kind, with images, documents, folders and more in rows, or as a list with filters and previews. Settings → Pocket.
- Settings: Arabic, laid out right to left, and Spanish, French, Italian, Portuguese (Portugal and Brazil) and Turkish. Settings → General.
- Settings: One Settings window with a page for each feature and a How to card on each page, and seven themes for it and the menu bar panel. Settings → General.
- Welcome: A short setup on the first launch: pick a language and a look, try the wheel on a sample file, and choose what it shows.

### Fixed
- Settings: Choosing a folder or a PDF while a drag was going on could close Vento.
