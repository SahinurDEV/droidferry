<div align="center">

<img src="assets/icon.svg" width="112" alt="">

# DroidFerry

**Android file transfer for Mac.** Plug in your phone, drop your files, done.

[![Build](https://github.com/SahinurDEV/droidferry/actions/workflows/build.yml/badge.svg)](https://github.com/SahinurDEV/droidferry/actions/workflows/build.yml)
[![Release](https://img.shields.io/github/v/release/SahinurDEV/droidferry)](https://github.com/SahinurDEV/droidferry/releases/latest)
[![MIT licence](https://img.shields.io/github/license/SahinurDEV/droidferry)](LICENSE)

### [Download for Mac](https://github.com/SahinurDEV/droidferry/releases/latest/download/DroidFerry-macOS.dmg)

One download for every Mac: Apple Silicon and Intel, macOS 10.15 Catalina or newer

[Website](https://sahinurdev.github.io/droidferry/)

</div>

![The phone's camera folder in DroidFerry, with a sidebar of its folders](assets/screenshot.png)

Windows can open an Android phone in its file manager. A Mac cannot, and Google's Android File Transfer has been discontinued. DroidFerry fills that gap: a small, free, open source app that shows your phone's files. Drag files in, drag files out.

Nothing needs to be installed on the phone. There is no account, no ads and no tracking. The only thing DroidFerry asks the internet is GitHub, once at start, for the number of the newest version.

## Install

1. [Download DroidFerry](https://github.com/SahinurDEV/droidferry/releases/latest/download/DroidFerry-macOS.dmg) and open the file.
2. Drag DroidFerry onto the Applications folder.
3. Open it from Applications. DroidFerry is not signed with a paid Apple certificate, so macOS blocks it the first time. Go to **System Settings → Privacy & Security** and choose **Open Anyway**. You only do this once.

## Connect your phone

1. Use a USB cable that carries data. Some charging cables do not.
2. Unlock the phone.
3. Swipe down, tap its USB notification and choose **File transfer**.

DroidFerry connects by itself. If the phone is only charging, DroidFerry says so and shows what to tap.

## What it does

- **Drop from anywhere.** Drag files or whole folders from Finder or the desktop onto a phone folder. Drop on empty space to use the open folder, or hold over a folder for a moment to open it.
- **Drag back out.** Drag files or folders from the phone to the desktop, a Finder window, or an app that takes files.
- **Open files straight from the phone.** Double-click a video, a song, a picture or a document to open it in its Mac app, or press Space for Quick Look.
- **Import new photos with one click.** The camera folder goes to `Pictures/DroidFerry` on your Mac. Click again next week and only the new photos and videos are copied.
- **A list of copies.** Each copy has its own line with its number, progress, speed and time left. Pause one and go on later, or cancel one and the others go on.
- **Know when it is done.** The Dock icon shows the progress, and a notification says when the copies are finished while you work in another app.
- **Copies carry on where they stopped.** Copy a folder again and only what is missing is copied. If the cable comes out, plug it in again and the copies go on by themselves. A big file from the phone that was paused or cut off goes on in the middle. If a file fails, the others still go, and Retry sends only the ones that did not.
- **Your files are safe.** A file with the same name and size is left alone. When you drop a different file with a name that the phone folder already has, DroidFerry asks: keep both, replace or skip. Nothing is ever replaced without asking. A download that stops never leaves half a file under its real name.
- **Looks like Finder.** A sidebar with the phone's folders and your own favourites, back and forward, a path bar, icons or a list, photo thumbnails and sort.
- **Search the whole phone.** Type a name and press Return: DroidFerry looks through every folder and shows where each hit is.
- **Tidy up the phone** from the right-click menu: New Folder, Rename and Delete, with names typed in place.
- **Feels at home,** with light and dark mode and Finder's shortcuts (⌘O, Space, Return, ⌘⌫, ⇧⌘N, ⌘↑, ⌘[).

## Roadmap

- [x] Drag files both ways
- [x] A list of copies, with cancel for each one
- [x] Copy again and only what is missing is copied
- [x] Carry on by itself after the cable was out
- [x] Retry the files that did not go
- [x] Time left
- [x] Open files straight from the phone, and Quick Look
- [x] A Finder-style window with a sidebar and a right-click menu
- [x] Pause a copy and go on later
- [x] Carry on in the middle of a big file (phone to Mac)
- [x] Ask what to do when a name is taken: skip, keep both or replace
- [x] A notification when the copies are finished, and progress on the Dock icon
- [x] Import new photos with one click
- [x] Favourite folders in the sidebar
- [x] Search the whole phone
- [x] Tell when a new version is out
- [ ] Carry on in the middle of a big file (Mac to phone)
- [ ] An app signed by Apple, so that macOS opens it without a warning

## Help

### "Another program is using the phone"

macOS runs a camera service, `ptpcamerad`, that takes phones for itself. The old Android File Transfer app does the same. Quit Photos, Image Capture and Android File Transfer, then try again. If that is not enough, DroidFerry offers a button that stops the camera service and connects. macOS starts the service again by itself.

### The phone does not show up

Unlock the phone, swipe down, tap the USB notification and choose **File transfer** (some phones say **MTP**). Most phones start in charging-only mode every time you plug them in. If there is no such notification, the cable probably only charges; try another one. If your Mac asks to allow the accessory, choose Allow.

Tired of choosing it every time? In the phone's **Developer options**, set **Default USB configuration** to **File transfer**.

Still nothing? Click **Phone not showing up?** in the app, copy the USB report, and [open an issue](https://github.com/SahinurDEV/droidferry/issues/new/choose).

### The window is empty or looks broken on an old macOS

DroidFerry draws its window with the Safari engine that is on your Mac. On macOS 10.15, 11 and 12, install the latest Safari from Software Update; DroidFerry needs version 15.4 or newer.

### Known limits

- DroidFerry is new. Automated tests run on macOS with a simulated USB phone, but few real phones have been tried yet. Keep a second copy of anything you cannot lose, and please [report how your phone works](https://github.com/SahinurDEV/droidferry/issues/new/choose).

## Build it yourself

You need [Rust](https://rustup.rs) 1.92 or newer, [Node.js](https://nodejs.org), and Xcode's command line tools (`xcode-select --install`).

```sh
git clone https://github.com/SahinurDEV/droidferry.git
cd droidferry
npm install
npm run dev      # run the app
npm test         # run the tests, no phone needed
npm run build    # make the app and the DMG
```

The code also builds on Windows, which is handy for development, but releases are for macOS only.

DroidFerry is built on [Tauri](https://tauri.app) and [mtp-rs](https://github.com/vdavid/mtp-rs). See [CONTRIBUTING.md](CONTRIBUTING.md) for how the code is laid out.

## Licence

[MIT](LICENSE). DroidFerry is an independent project with its own code. It is not made or endorsed by Google or Apple. Android is a trademark of Google LLC. Mac and macOS are trademarks of Apple Inc.
