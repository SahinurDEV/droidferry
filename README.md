<img src="assets/icon.svg" width="96" alt="">

# DroidFerry

Move files between an Android phone and your computer over a USB cable. Free and open source, for macOS and Windows.

![DroidFerry with phone files on the left and computer files on the right](assets/screenshot-light.png)

Nothing needs to be installed on the phone. DroidFerry has no account, no ads and no tracking, and it does not use the internet.

## What it does

- Shows phone files and computer files side by side.
- Copies files and whole folders both ways: drag them across, use the buttons, or drop them in from Finder or Explorer.
- Shows progress and speed, lets you cancel, and queues further copies.
- Never overwrites: if a name is taken, the copy becomes `photo (1).jpg`.
- Never leaves half a file under its real name when a download stops.
- Shows photo thumbnails and previews, filters and sorts, and creates, renames and deletes on the phone.
- Follows your system's light or dark mode.

![A large copy in progress, in dark mode](assets/screenshot-dark.png)

## Status

This is version 0.1, an early release. Please read this before trusting it with your only copy of something.

| Tested | Not tested yet |
| --- | --- |
| The Windows app, against the built-in demo phone, which speaks the real MTP protocol | Real phones |
| Copying, cancelling, renaming and deleting, by automated tests | Running the app on a real Mac |

Tried it with your phone? [Open an issue](https://github.com/SahinurDEV/droidferry/issues) with the phone model and what happened, good or bad.

## Get it

Every push is built by GitHub Actions. Open the latest successful run on the [Actions page](https://github.com/SahinurDEV/droidferry/actions), sign in to GitHub, and download `DroidFerry-macOS` (Apple Silicon and Intel) or `DroidFerry-Windows`. You can also build it yourself, as described below.

The builds are not signed with a paid certificate, so the system warns you the first time:

- **macOS:** open the app once, then go to System Settings → Privacy & Security and choose **Open Anyway**.
- **Windows:** in the SmartScreen window, choose **More info**, then **Run anyway**.

## Connect a phone

1. Use a USB cable that carries data. Some charging cables do not.
2. Unlock the phone.
3. Open its USB notification and choose **File transfer**.

No phone nearby? Choose **Open the demo phone** in the app.

### "Another program is using the phone" on macOS

macOS runs a camera service, `ptpcamerad`, that takes phones for itself. The old Android File Transfer app does the same. Quit Photos, Image Capture and Android File Transfer, then try again. If that is not enough, DroidFerry offers a button that stops the camera service. macOS starts it again by itself.

## Build it

You need [Rust](https://rustup.rs) 1.92 or newer, [Node.js](https://nodejs.org), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```sh
npm install
npm run dev      # run the app
npm test         # run the tests, no phone needed
npm run build    # make an installer
```

Linux is not built or tested here. It may work from source; you would need a udev rule that lets your user access the phone.

## How it is put together

- `ui/`: the window, in plain HTML, CSS and JavaScript with no build step.
- `src-tauri/src/lib.rs`: the commands the window can call.
- `src-tauri/src/transfer.rs`: copying in both directions.
- `src-tauri/src/names.rs`: makes file names from the phone safe.
- `src-tauri/src/demo.rs`: the demo phone.

It is built on [Tauri](https://tauri.app) and [mtp-rs](https://github.com/vdavid/mtp-rs).

## Contributing

Bug reports and pull requests are welcome. Please run `npm test` and `cargo fmt` and `cargo clippy --all-targets` in `src-tauri` first.

## Licence

[MIT](LICENSE). DroidFerry is an independent project with its own code. It is not made or endorsed by Google. Android is a trademark of Google LLC.
