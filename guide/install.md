[← Guide](README.md)

# Install

Download Vento, install it on your system, and remove it again.

## Download

Vento is in **early beta**. If something breaks or feels off, please
[open an issue](https://github.com/fathialamre/vento/issues).

| System | Get it | Needs |
|---|---|---|
| **macOS** | **[Download the latest Vento](https://github.com/fathialamre/vento/releases/latest)** (`vento-…-macos-arm64.dmg`, or the `.zip` with the same files) | macOS 13 or later on Apple Silicon (M1 or newer). On an Intel Mac, [build it yourself](../BUILDING.md). |
| **Windows** | The setup comes with the next release. Until then, [build it yourself](../BUILDING.md#windows). | Windows 10 or 11, on an x64 or ARM64 PC. |
| **Linux** | **[Download the latest Vento](https://github.com/fathialamre/vento/releases/latest)** (`vento_…_amd64.deb`, or `_arm64.deb` on an ARM64 PC) on Ubuntu, or install from source on Fedora and elsewhere, see [Linux](#linux). | GNOME 46 to 50 on Wayland. Ubuntu 24.04 or later for the package. |

Not there yet:

- **Windows:** Copy from screen, Share, and HEIC in Convert.
- **Linux:** Share, and updating itself.

On macOS, Vento asks for no special permissions: no Accessibility, no Input
Monitoring. Only [Copy from screen](copy-from-screen.md) asks for Screen
Recording, the first time you use it, and [Screenshots](screenshots.md), if you
turn it on, may ask to see the folder your screenshots are saved in.

On macOS and Windows, Vento checks for new versions and updates itself (see
[Privacy and network](privacy.md)). Mac versions before 0.3.0 cannot do
this yet, so if you have one, update it by hand once: download the latest disk image
and replace `Vento.app` as in [Install](#install-and-first-launch) below.

## Install and first launch

### macOS

1. Open the `.dmg` you downloaded. A window opens with `Vento.app` and a link to
   **Applications** (from the zip you get a `vento-…` folder with `Vento.app` in it).
2. Drag `Vento.app` onto **Applications**.
3. Open it.

Vento is not notarized by Apple yet, so the first time you open it macOS stops it
with a warning. You only need to get past this once.

**macOS 15 Sequoia and later**

1. Open Vento. macOS says it could not verify it. Click **Done**.

   ![macOS dialog saying Vento could not be verified](../site/assets/gatekeeper-15-blocked.png)

2. Open **System Settings → Privacy & Security** and scroll down to the message
   about Vento. Click **Open Anyway**, confirm with your password or Touch ID,
   then click **Open** in the last dialog.

   ![Privacy & Security settings: "Vento" was blocked to protect your Mac, with an Open Anyway button](../site/assets/gatekeeper-15-open-anyway.png)

**macOS 13 Ventura and 14 Sonoma**

1. In Applications, hold **Control** and click `Vento.app` (or right-click it).
2. Choose **Open**, then **Open** again in the dialog.

<details>
<summary>Still blocked?</summary>

If macOS says Vento "is damaged and can't be opened", it is reacting to the
download mark on the app, not to a real problem. Open the **Terminal** app,
paste this line and press Return, then open Vento again:

```sh
xattr -dr com.apple.quarantine /Applications/Vento.app
```

It removes the "downloaded from the internet" mark from Vento only.
</details>

Vento lives in the menu bar, not in the Dock. Look for this icon at the top of
your screen: <img src="../.github/assets/menu-bar.png" alt="Vento menu bar icon" height="22">

The first time you use [Copy from screen](copy-from-screen.md), a Vento window
explains why it needs Screen Recording and opens System Settings, where you switch
it on for Vento (macOS may also show its own prompt). After you switch it on,
macOS may ask you to reopen Vento. After each Vento update, switch it on again; if the switch does nothing,
remove Vento with the minus button and add it again.

### Windows

Run `vento-…-windows-setup.exe`. It installs Vento for you alone, with no
administrator rights, in `%LOCALAPPDATA%\Programs\Vento`, and starts it when you
sign in unless you untick that. One setup works on x64 and ARM64 PCs. Vento sits
in the notification area by the clock. If Windows says it protected your PC,
click **More info**, then **Run anyway**.

Until the first setup is published, [build it yourself](../BUILDING.md#windows).

### Linux

Vento runs on GNOME on Wayland. A small GNOME Shell extension, installed with
it, tells Vento about the pointer, your drags and the clipboard, which Wayland
hides from apps. On Ubuntu 24.04 or later, install the package from the
[latest release](https://github.com/fathialamre/vento/releases/latest), in the
folder you downloaded it to:

```sh
sudo apt install ./vento_*_amd64.deb   # ./vento_*_arm64.deb on an ARM64 PC
```

It puts the app and the extension in place, turns the extension on and starts
Vento at every login. Log out and back in once so GNOME loads the extension.
The first launch asks you to allow Vento's global shortcuts.

On Fedora and elsewhere with GNOME, the `.deb` does not install: build it from
source instead. The install script puts the
app, its launcher, the extension and a start at login in place for your user:

```sh
# Ubuntu
sudo apt install build-essential libfontconfig1-dev libxkbcommon-dev libglib2.0-dev libheif-dev libpoppler-glib-dev libxkbcommon-x11-0
# Fedora
sudo dnf install gcc pkgconf-pkg-config fontconfig-devel libxkbcommon-devel glib2-devel libheif-devel poppler-glib-devel libxkbcommon-x11 tesseract tesseract-langpack-eng tesseract-langpack-ara
git clone https://github.com/fathialamre/vento.git
cd vento
scripts/install-linux.sh
```

Fedora releases shipping GNOME 46 to 50 are the ones that fit; a newer GNOME
needs the extension's `shell-version` list to grow first. On Fedora, HEIC in
Convert also needs the libde265 and x265 plugins, which Fedora does not ship;
with RPM Fusion's free repository enabled, `libheif-freeworld` provides them.
Without them HEIC is just not offered.

It needs [Rust](https://rustup.rs) and about 7 GB of memory for the release
build. Log out and back in once so GNOME loads the extension. To update, pull
the code and run the script again. More in [BUILDING.md](../BUILDING.md#linux).

### The first launch

Vento opens a short setup the first time: pick a language and a look, try the wheel on a sample file, and choose what it shows.

## Uninstall

- **macOS:** right-click the menu bar icon, choose **Quit Vento**, and move
  `Vento.app` from Applications to the Trash. To remove its settings, Pocket and
  clipboard history too, delete the folder `~/Library/Application Support/vento`.
- **Windows:** uninstall Vento from **Settings → Apps → Installed apps**. Your
  settings and Pocket stay in `%APPDATA%\vento`; delete that folder to remove them.
- **Linux:** run `sudo apt remove vento` if you installed the Ubuntu package, or
  `scripts/install-linux.sh --uninstall` if you built it (as on Fedora). Both keep your
  settings and data in `~/.config/vento` and `~/.local/share/vento`.
