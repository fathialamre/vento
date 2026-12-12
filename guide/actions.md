[← Guide](README.md)

# The actions

Everything the wheel can do with the files you drag.

The wheel shows **Pocket, Copy, Move, Copy path** and **Terminal** at first.
**Copy to, Archive, Convert, Info, PDF, Rename, Share** and **Markup** are off until you switch them
on in the **Wheel** page of the Settings window, where you can also change the
order. The wheel holds 12 actions, so to switch one on when 12 are showing, turn
another one off first.

## Pocket

A shelf for things you are carrying between places. Drop a file on **Pocket** and
it waits in the [island](island.md#the-island) at the top of the screen. Later, drag it
from the island into any folder or app.

![Releasing a file on Pocket, the island appearing at the top of the screen, then dragging the file from the island into the Clients folder](../.github/assets/pocket.gif)

Other ways to add to the Pocket: drop onto the island, or press **⌃⌥P**
(Control-Option-P; Ctrl+Alt+P on Windows and Linux). Click items to select several and
drag them together, or use **Drag all** at the bottom right. The x on an item
removes it and **Clear** empties the Pocket; both can be undone. Removing an item
never deletes your file.

The Pocket has two looks, switched with the two buttons beside **Drag all**:

- **By kind** (the default) groups the items: **Images, Video, Audio,
  Documents, Archives, Folders** and **Other**, each a row of tiles. Pictures
  show as pictures. **Drag N** beside a group takes all its files along; its
  name, or the **+N** tile at the end of a full row, opens the list on just that
  kind.
- **List** shows every item as a row with what it is, its size and its folder,
  and chips along the top to show only one kind. Hover a row for **Show in
  Finder**, **Copy path** and **x**; the arrow at its end opens a preview under
  it: the picture, what a folder holds, or the item's kind, size, place and when
  it came in. **Kinds** at the top left goes back.

Drag a tile or a row out like any item. Which look the island opens on is set
in **Settings → Pocket**.

## Copy

Puts the file on the clipboard, as if you had pressed ⌘C in Finder (Ctrl+C in
Explorer or Files). Paste it anywhere with ⌘V (Ctrl+V).

## Move

Let go on **Move** and a folder picker opens. Faster: **hold** on Move for a
moment and a ring of folders opens around it, with the places you moved things to
recently and the folders you pinned. Let go on a folder and the file goes there.

![Holding on Move until a ring of folders opens, then releasing on Projects; a notice offers Undo](../.github/assets/move-ring.gif)

Changed your mind? Click **Undo** on the notice, or choose **Undo last move** from
the menu bar icon.

Pin up to seven folders on the **Move** page of the Settings window.

## Copy to *(off at first)*

Works like Move, with the same folder ring, but copies instead. Undo removes
the copies, as long as you have not changed them since.

## Archive *(off at first)*

Zips what you dragged, or unzips it if it is already an archive. Drop a folder
and you get a zip next to it; drop a zip, rar or 7z file and it is extracted next
to it.

![Releasing a folder on Archive to make a zip, then releasing the zip on Archive to extract it](../.github/assets/archive.gif)

Password-protected archives ask for the password. Vento never overwrites a file
(you get `Archive (2).zip` instead), and **Undo** moves what it made to the Trash.

![Window asking for the password of Private.zip](../.github/assets/archive-password.png)

## Convert *(off at first)*

Changes an image to another format. **Hold** on Convert for a moment and a ring
of formats opens: JPEG, PNG, HEIC, WebP, TIFF, GIF and BMP. Let go on one and
the new image appears next to the original, which is never touched. Drop several
images and they are all converted.

Vento reads the picture itself, not the file name, so a `.png` that is really a
JPEG still works. Photos stay upright, colours are kept, and transparent areas
become white when you pick JPEG or BMP. Vento never overwrites a file (you get
`photo (2).jpg` instead), and **Undo** moves what it made to the Trash.

## Markup *(off at first)*

Draws on a picture, on macOS, Windows and Linux. Drag an image and let go on
**Markup**: a window opens with the picture. You can also open any screenshot in it
from the [Screenshots](screenshots.md#screenshots) card or tab, whether or not Markup is on
the wheel. Drop several images and the first one opens. The cell is dimmed when
nothing you are dragging looks like a picture.

Pick a tool along the top: **Select** (click a mark to move, resize or delete
it), **Crop**, **Brush**, **Arrow**, **Box**, **Circle**, **Line**, **Step** (numbered badges: 1, 2,
3…), **Text** (Arabic joins and reads right to left) and **Blur**, which turns
an area into flat blocks so an email or a name cannot be read back, even from
the saved file. **Brush** has five kinds: Pen, Marker, Highlighter, Pencil and
Neon; click it again to choose. There are three line widths, and the **Colour**
button opens a colour wheel with Brightness, Opacity, a Hex field and an
eyedropper that picks a colour from the picture, beside your four most recent
colours. **Undo** and **Redo** (⌘Z, ⇧⌘Z, or Ctrl+Z and Ctrl+Shift+Z on Windows and Linux)
cover every change.

**Background** puts the picture on a soft backdrop. Press **Random background**
for a new one every time, or pick one of seven (Sunset, Sky, Ocean, Peach,
Pastel, Graphite, Vento), then set the padding, the corners, the shadow and the
size (Auto, 16:9, 1:1 or 4:3). What the window shows is what is saved.

Nothing is written until you press **Save**, which offers three choices:

- **Add to Pocket** adds the picture to the Pocket, ready to drag out of the
  island into a chat or a mail.
- **Save next to the original** writes a new file in the same folder
  (`screenshot (edited).png`). The notice has **Undo**, which moves it to the
  Trash. If the folder cannot be written, the menu says so and offers **Add to
  Pocket** instead.
- **Discard edits** closes the window and writes nothing.

The original is never changed. The result is always a PNG with no location or
camera details from the original, and Vento never overwrites a file (you get
`screenshot (edited) (2).png` instead). Closing a window with edits asks first. The
window remembers your tool, brush, colour, widths and Background choices for
next time.

## PDF *(off at first)*

Works on PDF files, on macOS, Windows and Linux. Drag one or more PDFs and let go
on **PDF**: a window opens that shows every page. The cell is dimmed when
nothing you are dragging is a PDF.

In the window you can put several files together in one (drop more PDFs on it
or use **Add**), delete pages, drag pages into a new order and rotate them. The
files are listed in a sidebar (**Files** hides or shows it); click one to select
its pages. Nothing is written until you ask:

- **Save as new PDF** (⌘S, or Ctrl+S on Windows and Linux) writes the pages as they now stand.
- **Extract** writes only the pages you selected.
- **Split** cuts the file into several: every page, every N pages, or at the
  places you click between pages.
- **Images** turns pages into PNG or JPEG pictures, at **Print** (300 DPI) or
  **Screen** (150 DPI) quality.

Every result is new and sits next to the original, which is never changed: a
new file, or, for **Split** and for **Images** with several pages, a new
folder of files (`report split`, `report images`). Vento never overwrites a file
(you get `report (edited).pdf`, then `report (edited) (2).pdf`). Closing a
window with changes, or quitting Vento, asks whether to save them. The window's
footer says what was written, with **Show in Finder** (**Show in Explorer** on
Windows, **Show in Files** on Linux) and **Undo**; **Undo**
there, on the notice once the window has closed, or from the menu bar icon,
moves what was written to the Trash. A PDF that is locked with a password is
skipped.

## Rename *(off at first)*

Renames many files and folders at once, on macOS, Windows and Linux. Drag them
and let go on **Rename**: a window lists every item with its new name beside
it, and the new names change as you type. Nothing is renamed until you press
**Rename** (⌘↩, or Ctrl+Enter on Windows and Linux).

Pick a tool along the top to add a rule. Rules run in the order you added them,
each shown as a chip you can click to change or ✕ to remove:

- **Replace** finds text in every name and replaces it (leave **Replace with**
  empty to remove it), with **Match case** if you need it.
- **Add** puts text before or after the name.
- **Number** adds 001, 002… before or after the name, with the start, the
  number of digits and a separator you choose.
- **Case** makes names lowercase, UPPERCASE, Title Case, kebab-case or
  snake_case.
- **Extension** changes the part after the last dot: lowercase, UPPERCASE,
  replaced with another, or removed. Only the name changes: the file is not
  converted (that is what **Convert** is for).
- **Template** builds the whole name from parts: `{name}`, a counter `{n}`
  (`{n:3}` for 001), the folder's name `{folder}` and the date it was last
  changed `{modified}`.

Every rule but Extension leaves the extension alone, so `IMG_4821.HEIC` stays a
`.HEIC`. **⌘Z** (Ctrl+Z) in the window takes back the last change to the rules.
**Order** sorts the list, and with it the numbers, by **Name** (`2` before `10`),
**Date** modified (oldest first) or **Size** (smallest first), with **Reverse**;
folders always come first. **Folders** shows when you dragged a folder and is on
at first: switch it off to leave the folders' names alone. A folder is renamed
as one item; what is inside it is never touched. The window remembers your last
rules and order for next time.

A row that cannot be renamed turns red and says why: two items would get the
same name, the name is already taken in that folder, it is empty or too long, or
it has a character the system does not allow (`:` on macOS; `\ / : * ? " < > |`,
names such as `CON` and a dot or space at the end on Windows). **Rename** stays
off until every row is fine. Swapping two names, or changing only the case
(`.JPG` to `.jpg`), works.

Vento never overwrites a file. If anything goes wrong half-way, every name goes
back as it was and the notice says which item failed. **Undo** on the notice, or
**Undo last rename** from the menu bar icon, puts every old name back; an item
you have renamed, moved or deleted since is left as it is. Up to 5,000 items
can be renamed at once.

## Share *(off at first)*

Sends what you dragged with the Mac's own sharing (macOS only for now). Let go
on **Share** and AirDrop opens with your files in it, ready for you to pick a
device. On a Mac without AirDrop, the system's share menu opens instead.

**Hold** on Share for a moment and a ring opens: **Messages, Mail, Notes** and
**More…**. Let go on one and its window opens with your files in it. **More…**
opens the system's share menu, which lists every app that can share, such as
WhatsApp or Telegram when their share extensions are on. A Mac without
Messages, Mail or Notes simply has fewer cells on the ring.

Everything goes as it is, folders too. AirDrop sends a folder, and Mail zips it
itself. When a service cannot take what you dropped, a notice says so. Notes
cannot take a folder together with files: drop the folder on its own, or zip it
with **Archive** first (switch Archive on in **Settings → Wheel** if it is not
on the wheel).

Share writes nothing, so there is nothing to **Undo**, and it asks for no
permission. A notice appears only when something goes wrong; otherwise the
service's own window is all you see.

## Copy path

Copies the full path of the file, ready to paste into a terminal, a chat or a
document.

## Terminal

Opens a Terminal window in the folder (or in the folder that holds the file).
You can pick iTerm or another terminal app in the settings.

## Info *(off at first)*

Shows how big a file or folder is. For a folder, the size counts up live, with
the three biggest things inside it.

<img src="../.github/assets/info.png" alt="Info window for the Photos folder: 15.7 MB, 5 files, with the three biggest files listed" width="346">
