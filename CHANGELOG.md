# Changelog

## 0.7.0

Seven things that make DroidFerry nicer to use every day.

- **Import Photos.** A button in the sidebar copies the phone's camera folder to `Pictures/DroidFerry` on your Mac. What is already there is left alone, so every click brings only the new photos and videos. **Show** opens the folder in Finder.
- **Pause and go on.** Every copy has a pause button. A big file that comes from the phone goes on in the middle, also after the cable was out. A file that goes to the phone starts again from its beginning: phones do not take half a file.
- **Keep both, replace or skip.** Drop a file on a phone folder that has another file of that name, and DroidFerry asks what to do. Before, it always kept both. Replace removes the old file only when the new one is whole on the phone.
- **Dock progress and a notification.** The Dock icon shows how far the copy is. When the copies finish while you are in another app, a notification says so and the Dock icon jumps once.
- **Favourites.** Right-click a folder and choose **Add to Sidebar**. Your favourites are remembered for each phone.
- **Search the whole phone.** Type in the search box and press Return, or choose **Whole Phone** under it. Every hit says in which folder it is; **Show in Its Folder** goes there.
- **New version?** DroidFerry asks GitHub once at start for the newest version number and shows a button when there is one. Nothing about you or your files is sent.
- In a question, ⌘ and the first letter of an answer chooses it, as in other Mac apps.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications, replacing the old one. The app is not signed with a paid Apple certificate, so macOS blocks it the first time: open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.

## 0.6.1

The phone opens sooner after the cable goes in.

- DroidFerry looks for a phone about three times as often while it waits for one, so it notices the cable sooner.
- On a Mac where you already let DroidFerry stop the macOS camera service, it now does so at the first try. Before, every connection first failed once and was tried again.
- A folder listing and every thumbnail asked the phone one question more than needed. That question is gone, so folders and pictures appear sooner.
- **Help → the report** now ends with how long connecting and the last folder took. If the phone is still slow, send those lines.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications, replacing the old one.

## 0.6.0

A window that looks and works like Finder, and files that open straight from the phone.

- **Open a file from the phone.** Double-click a video, a song, a picture or a document and it opens in its Mac app. Press Space to look at it in Quick Look. DroidFerry fetches the file first, so a big video takes a moment; the copy is removed when DroidFerry quits.
- **A Finder-style window.** A sidebar with the phone's storage and its top folders, back and forward, a path bar at the bottom, and a list with Date Modified, Size and Kind.
- **A menu under the pointer.** Right-click for Open, Quick Look, Rename, Delete, New Folder and sorting. The same menu is behind the ⋯ button.
- **Rename and New Folder in place,** as in Finder: press Return on an item and type. The old dialog boxes are gone.
- **Clearer copies.** The list says "Copying 2 of 5", each line has its number, a percentage and "File 3 of 12", and the bar moves while it works.
- **The phone's USB choice, drawn.** While the phone is only charging, DroidFerry plays what to tap on the phone: the USB notification, then **File transfer**.
- **Quicker to browse.** A folder that you opened before is shown at once and checked in the background.
- Files can be dropped on a folder in the sidebar and on the path bar.
- New keys: ⌘O open, Space Quick Look, Return rename, ⇧⌘N new folder, ⌘[ and ⌘] back and forward, ⌘1 and ⌘2 icons or list, ⌘F search.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications, replacing the old one. The app is not signed with a paid Apple certificate, so macOS blocks it the first time: open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.

## 0.5.0

A list of copies, and copies that carry on where they stopped.

- **A list of copies.** Every copy has its own line: what runs now, what waits, what is finished. Cancel one copy with its × and the others go on, or cancel them all.
- **Copy again, and only the rest is copied.** A file that is already there with the same name and size is left alone, and a folder that is already there is filled up. This works in both directions. If a copy of 500 photos stopped after 300, drag the folder again and the other 200 are copied. Before, the second copy was a whole new "Folder (1)".
- **The cable came out?** Plug the phone in again. DroidFerry connects and goes on with the copies that were not finished.
- **One bad file does not stop the rest.** The copy goes on, the line then says which files did not go, and Retry sends only those.
- **Time left.** Each running copy shows its speed and about how long it still takes.
- **Finds more phones.** macOS leaves some phones switched off on USB, and they then looked as if they were only charging. DroidFerry now asks the phone itself whether it offers file transfer.
- An iPhone is no longer opened as if it were an Android phone.
- The USB report says more about each phone, to make problems easier to solve.

**Install:** download `DroidFerry-macOS.dmg`, open it, and drag DroidFerry to Applications, replacing the old one. The app is not signed with a paid Apple certificate, so macOS blocks it the first time: open it once, then go to System Settings → Privacy & Security and choose **Open Anyway**.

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
