# Changelog

## 0.4.0

Drag files straight from the phone to your Mac.

- Drag files or folders out of the window and drop them where you want them: the desktop, any Finder window, or an app that takes files. They are copied there. Drag one file, or select several and drag them together.
- Dragging works at once, even when another window is in front.
- A simpler window. The "Copy to Downloads", "Change folder", "Add files", "Refresh" and "Show hidden" controls are gone; Rename and Delete appear when something is selected.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications, replacing the old one. The app is not signed with a paid Apple certificate, so macOS blocks it the first time: open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.

## 0.3.0

Fixes a phone that seemed not to be found.

- A phone that is plugged in but only charging looked the same as no phone at all. DroidFerry now names the phone and says how to turn on file transfer, then connects by itself.
- Problems while looking for phones are shown instead of hidden.
- **Phone not showing up?** lists what to check, with a USB report that you can copy into a bug report. It has no serial numbers.
- After you let DroidFerry stop the macOS camera service once, it does so by itself for the next phone.
- The demo phone is no longer in the window.
- Every release is now tested on a Mac with a simulated USB phone and real mouse drags from Finder.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications, replacing the old one. The app is not signed with a paid Apple certificate, so macOS blocks it the first time: open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.

## 0.2.0

First public release, for Apple Silicon and Intel Macs with macOS 10.15 or newer.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications. The app is not signed with a paid Apple certificate, so macOS blocks it the first time: open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.

- Drop files and folders from anywhere on your Mac onto a phone folder, or onto empty space to use the open folder.
- Hold files over a folder for a moment to open it.
- Copy files from the phone to Downloads or a folder you choose.
- Progress, speed, cancel, and a queue for further copies.
- Photo thumbnails and previews, icons or list, filter, sort, and dark mode.
- Create, rename and delete on the phone.
- A demo phone, to try the app without a phone.

This is an early release that has not been tested with many phones. Please [report how yours works](https://github.com/SahinurDEV/droidferry/issues/new/choose).
