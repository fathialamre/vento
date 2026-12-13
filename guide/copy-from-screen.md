[← Guide](README.md)

# Copy from screen

Copy the text of anything on screen.

Copy the text from anything on your screen, even a picture, a video or an app
that won't let you select it, on macOS and Linux. Press **⌃⌥T** (Control-Option-T;
**Ctrl+Alt+O** on Linux, where Ctrl+Alt+T opens a terminal), or choose
**Copy from screen** in the menu bar menu. The screen dims. Drag a rectangle over
the text and let go: the text inside it is on your clipboard, ready to paste with
⌘V. Esc, a right click, or a click without dragging cancels.

It reads English and Arabic on your Mac, with nothing sent anywhere. Arabic needs
a recent macOS; older versions may read only some languages. It needs macOS 14 or
later, and asks for **Screen Recording** the first time you use it (see
[install](install.md#install-and-first-launch) for what to do after an update). macOS 15
and later may ask you from time to time to confirm that Vento can keep recording
the screen; that is normal. On Linux, the Vento extension dims the screen and
Tesseract reads the text, also on your computer; the Ubuntu package brings it
with English and Arabic. A build from source needs Tesseract installed by
hand: on Fedora, `tesseract` with `tesseract-langpack-eng` and
`tesseract-langpack-ara`. Change the shortcut on the **Copy from
screen** page of the Settings window.
