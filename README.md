<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/logo-dark.png">
    <img src=".github/assets/logo-light.png" alt="Vento" width="320">
  </picture>
</p>

<p align="center">A wheel of quick actions that opens right under the file you are dragging.</p>

<p align="center">
  <a href="https://github.com/fathialamre/vento/releases/latest"><img src="https://img.shields.io/github/v/release/fathialamre/vento?label=release&color=FF6A1A" alt="Latest release"></a>
  <a href="https://github.com/fathialamre/vento/releases"><img src="https://img.shields.io/github/downloads/fathialamre/vento/total?color=FF6A1A" alt="Downloads"></a>
  <a href="https://github.com/fathialamre/vento/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/fathialamre/vento/ci.yml?branch=main&label=CI" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/fathialamre/vento?color=blue" alt="License: GPL-3.0"></a>
  <br>
  <img src="https://img.shields.io/badge/macOS-13%2B-111A2E?logo=apple&logoColor=white" alt="macOS 13+">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-111A2E" alt="Windows 10 and 11">
  <img src="https://img.shields.io/badge/Linux-GNOME-111A2E?logo=linux&logoColor=white" alt="Linux with GNOME">
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/Rust-Slint-111A2E?logo=rust&logoColor=white" alt="Written in Rust with Slint"></a>
  <a href="https://github.com/fathialamre/vento/stargazers"><img src="https://img.shields.io/github/stars/fathialamre/vento?style=flat&color=FF6A1A" alt="GitHub stars"></a>
</p>

<p align="center">
  <a href="https://fathialamre.github.io/vento/">Website</a> ·
  <a href="https://github.com/fathialamre/vento/releases/latest">Download</a> ·
  <a href="guide/README.md">Guide</a> ·
  <a href="CHANGELOG.md">What's new</a> ·
  <a href="https://github.com/fathialamre/vento/issues">Report an issue</a>
</p>

![Dragging a photo in Finder, pressing Ctrl to open the Vento wheel, holding on Convert and releasing on WebP; the notch reports the converted file and the new WebP appears in the folder](.github/assets/wheel-convert.gif)

Start dragging a file, press **Ctrl**, and a small wheel opens under the pointer.
Let go over an action: copy the file, move it to a folder you use often, zip it,
turn an image into JPEG, PNG, HEIC, WebP and other formats, park it in the
Pocket for later, and more. Let go anywhere else and the drop works as it
always did.

Vento runs on macOS, Windows and Linux (GNOME). It is free and open source.

## Get it

| System | Download | Needs |
|---|---|---|
| **macOS** | **[Vento for Mac](https://github.com/fathialamre/vento/releases/latest)** (`vento-…-macos-arm64.dmg`) | macOS 13 or later on Apple Silicon |
| **Linux** | **[Vento for Ubuntu](https://github.com/fathialamre/vento/releases/latest)** (`vento_…_amd64.deb` or `_arm64.deb`); on Fedora, [build it from source](BUILDING.md#linux) | GNOME 46 to 50 on Wayland; Ubuntu 24.04 or later for the package |
| **Windows** | The setup comes with the next release; until then [build it yourself](BUILDING.md#windows) | Windows 10 or 11, x64 or ARM64 |

Vento is in **early beta**. The [install guide](guide/install.md) walks through
the first launch on each system. If something breaks or feels off, please
[open an issue](https://github.com/fathialamre/vento/issues).

## How it works

1. In Finder, Explorer or Files, **start dragging** a file or folder.
2. **While you are still dragging, press Ctrl**, or shake the pointer.
3. The wheel opens under the pointer. Move onto an action and let go.

Let go outside the wheel and the file drops wherever the pointer is, as usual.
More in [Your first drag](guide/first-drag.md).

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <a href="guide/actions.md#pocket"><img src=".github/assets/island-pocket.gif" alt="Dropping a picture on the notch to park it in the Pocket, then hovering the island: it opens with a soft spring, and its Clipboard tab lists recent copies"></a>
      <br><b><a href="guide/actions.md#pocket">Pocket</a></b>: park files at the top of the screen and drag them out later.
    </td>
    <td width="50%" valign="top">
      <a href="guide/actions.md#move"><img src=".github/assets/move-ring.gif" alt="Holding on Move until a ring of folders opens, then releasing on Projects"></a>
      <br><b><a href="guide/actions.md#move">Move</a></b>: hold on Move and a ring of your folders opens. Undo is one click.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <a href="guide/actions.md#archive-off-at-first"><img src=".github/assets/archive.gif" alt="Releasing a folder on Archive to make a zip, then releasing the zip on Archive to extract it"></a>
      <br><b><a href="guide/actions.md#archive-off-at-first">Archive</a></b>: zip a folder, or extract a zip, rar or 7z file next to it.
    </td>
    <td valign="top">
      <a href="guide/actions.md#rename-off-at-first"><img src="site/assets/rename.png" alt="Rename window: a Replace rule turns IMG_ into Lisbon- and the extensions go lowercase, with every new name listed beside the old one"></a>
      <br><b><a href="guide/actions.md#rename-off-at-first">Rename</a></b>: rename many files at once with rules, and see every new name first.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <a href="guide/actions.md#pdf-off-at-first"><img src="site/assets/pdf.png" alt="PDF window with Report.pdf and Scans.pdf merged into eight pages, two of them selected"></a>
      <br><b><a href="guide/actions.md#pdf-off-at-first">PDF</a></b>: put PDFs together, reorder, rotate, delete, split or extract pages.
    </td>
    <td valign="top">
      <a href="guide/clipboard.md"><img src="site/assets/island-clipboard.png" alt="The island's Clipboard tab: an address, a link, text, a picture and a file, with filters along the top"></a>
      <br><b><a href="guide/clipboard.md">Clipboard</a></b>: what you copied, one shortcut away.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <a href="guide/screenshots.md"><img src="site/assets/island-shots.png" alt="The island's Screenshots tab: today's and yesterday's screenshots as thumbnails with their times and sizes"></a>
      <br><b><a href="guide/screenshots.md">Screenshots</a></b>: a card for each new screenshot: drag it, copy its text, or mark it up.
    </td>
    <td valign="top">
      <a href="guide/settings.md"><img src="site/assets/quick-awake.png" width="230" alt="Vento's Quick panel under the menu bar icon: Keep Awake is on for 47 more minutes"></a>
      <br><b><a href="guide/settings.md">Quick panel</a></b>: Copy text, the clipboard, Keep Awake and more, one click from the menu bar.
    </td>
  </tr>
</table>

And more: [Convert](guide/actions.md#convert-off-at-first) images between formats,
draw on them with [Markup](guide/actions.md#markup-off-at-first),
[copy text from the screen](guide/copy-from-screen.md), see a folder's size with
[Info](guide/actions.md#info-off-at-first), and on screens without a notch use the
[virtual island](guide/island.md#the-virtual-island). Vento speaks eight languages,
including Arabic from right to left. Everything is in the [guide](guide/README.md).

## Questions

**Does Vento need special permissions?**
On macOS, no Accessibility and no Input Monitoring. Only
[Copy from screen](guide/copy-from-screen.md) asks for Screen Recording, the first
time you use it, and [Screenshots](guide/screenshots.md), if you turn it on, may
ask to see the folder your screenshots are saved in.

**Does it send anything about me?**
No. On macOS and Windows it asks GitHub once a day whether a new version exists,
and nothing else: no analytics, no data about you or your files. See
[Privacy and network](guide/privacy.md).

**macOS says it cannot verify Vento.**
You only get past this once; the [install guide](guide/install.md#macos) shows how.

**Which Linux does it run on?**
GNOME on Wayland, versions 46 to 50. The package for Ubuntu 24.04 or later
installs a small GNOME Shell extension with it; on Fedora the package does not
install, so build from source instead. See [Linux](guide/install.md#linux).

**How do I remove it?**
See [Uninstall](guide/install.md#uninstall).

## For developers

Vento is written in Rust with a [Slint](https://slint.dev) interface:

```sh
git clone https://github.com/fathialamre/vento.git
cd vento
cargo run -p vento --release
```

[BUILDING.md](BUILDING.md) explains how the code is laid out, how to build each
system's release files, and the checks to run before sending a change.
[SETTINGS.md](SETTINGS.md) covers the settings file and where Vento keeps its data,
and [lang/README.md](lang/README.md) the translations. To help, start with
[CONTRIBUTING.md](CONTRIBUTING.md): bug reports, translations and code are all
welcome, Linux and Windows support especially.

## License

GPL-3.0-only. See [LICENSE](LICENSE).

Wheel icons are from [Tabler Icons](https://tabler.io/icons) 3.49.0, MIT-licensed
(see [crates/vento/ui/icons/LICENSE-tabler](crates/vento/ui/icons/LICENSE-tabler)).

Arabic is shown in [IBM Plex Sans Arabic](https://github.com/IBM/plex), under the
SIL Open Font License 1.1
(see [crates/vento/ui/fonts/LICENSE-ibm-plex](crates/vento/ui/fonts/LICENSE-ibm-plex)).
