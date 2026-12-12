[← Guide](README.md)

# The Quick panel and Settings

The Quick panel, the Settings window and the languages Vento speaks.

## The Quick panel and Settings

**Click** the Vento icon in the menu bar (on Windows, in the notification area;
on Linux, in the top bar) to open the Quick panel. It tells you
whether Vento is on or paused, with a button to pause or resume it, and puts the
things you reach for most one click away:

- **Copy text** starts [Copy from screen](copy-from-screen.md#copy-from-screen). It is left out on
  a Mac that cannot do that.
- **Clipboard** opens the island on your clipboard history.
- **Pocket** opens the island on the Pocket and says how many items it holds.
- **Keep Awake** keeps your computer awake, and its screen on unless you choose
  otherwise on the Keep Awake page of Settings. Click the tile to start or
  stop it, or pick how long below it: from 15 minutes up to 8 hours, until a time you
  choose, or until you stop it. The Keep Awake page of Settings picks those
  times (up to six, from 5 minutes to 24 hours) and what a click on the tile
  starts. While it runs a small cup shows beside the Vento icon; click the cup
  to open the panel.

After a move, copy or archive, an **Undo** row appears at the bottom. While Vento
is paused, Copy text, Clipboard and Pocket are greyed out; **Resume** brings them
back.

Choose **Settings…** to open the **Vento Settings** window. It stays open while
you work, and choosing Settings… again brings it forward. Pick a page on the left;
changes apply right away. Each page shows its settings on one panel, most with
a short line on what they do; General shows the looks and the themes as small
pictures to click. Every page but About ends with a **How to use** section that
shows how to use its feature in a few steps. Click its header to close it;
it stays closed until you open it again.

| Page | What it holds |
|---|---|
| General | The **Language** (one of the [eight](#languages), or follow the system), the key that opens the wheel, shaking to open it, your terminal app, how paths are copied, **Appearance** (follow the system, or always light or dark), and the **Theme** of the Quick panel and this window: Vento, GitHub, Catppuccin, Rosé Pine, Tokyo Night, Gruvbox or Nord. |
| Wheel | Honeycomb or petals layout; which actions show and in what order. |
| Move | Pinned and recent folders for the Move ring, and how long to hold. |
| Pocket | The Pocket shortcut, what happens after you drag items out, and which look it opens on: By kind or List. |
| Island | The [virtual island](island.md#the-virtual-island) or the other island, and the virtual island's shape, place, glass and shimmer; on a notch, whether it shows jobs. |
| Clipboard | Clipboard history on or off, its shortcut, and clearing it. |
| Copy from screen | Its shortcut. |
| Screenshots | Screenshots in the island on or off, the card on or off, and how long the card stays. |
| Keep Awake | The times the Quick panel offers, what a click on the tile starts, and whether the screen may turn off while Keep Awake runs. |
| About | The version, and on macOS and Windows the update status with **Check now** and a switch for the daily check; what's new in this version; a button that opens the settings file, and one that shows the licenses. |

The wheel, the Pocket and the notices that offer Undo keep their dark look
whichever Appearance or Theme you choose.

**Right-click** the icon for the same things as a menu: Copy from screen, the
clipboard history, the Pocket, the screenshots (when they are on), Keep Awake, undo the last move, copy or archive,
pause Vento, Settings…, open the settings file, or quit.

<img src="../.github/assets/menu.png" alt="Vento menu with Copy from screen, Open clipboard history, Open the Pocket, Start Keep Awake, Undo last move, Pause Vento, Settings…, Open settings file and Quit Vento" width="170">

Prefer a text file? Everything is also in `settings.toml`; see
[SETTINGS.md](../SETTINGS.md).

## Languages

Vento speaks **English**, **العربية** (Arabic), **Español**, **Français**,
**Italiano**, **Português (Portugal)**, **Português (Brasil)** and **Türkçe**.
In Arabic the whole interface is mirrored to read right to left. The windows, the
menu and the next notice change as soon as you pick a language, with no restart.

The language is English until you pick another in **Settings → General →
Language**. The first choice there, **Automatic (system language)**, follows your system's preferred languages (on Linux,
the `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` and `LANG` variables) and falls back to
English; each language is listed under its own name. Or set
`language` in `settings.toml` (see [SETTINGS.md](../SETTINGS.md)). To add another
language, see [lang/README.md](../lang/README.md).
