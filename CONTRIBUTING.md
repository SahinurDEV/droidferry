# Contributing

Bug reports, phone reports and pull requests are all welcome.

## Where things are

- `ui/`: the window, in plain HTML, CSS and JavaScript with no build step.
- `src-tauri/src/lib.rs`: the commands the window can call.
- `src-tauri/src/transfer.rs`: copying in both directions.
- `src-tauri/src/drag_out.rs`: dragging phone files to Finder, with macOS file promises.
- `src-tauri/src/names.rs`: makes file names from the phone safe.
- `src-tauri/src/usb.rs`: spots phones that only charge, and writes the USB report.
- `src-tauri/src/demo.rs`: the demo phone for development, a virtual MTP device.
- `tools/usb-phone/`: a simulated phone on the real macOS USB stack, and a test that uses the app with it. It runs in GitHub Actions; do not run it on your own Mac.
- `src-tauri/tests/`: tests that copy files over MTP to and from a virtual phone.

To start with the demo phone already open, run `npm run dev -- -- -- --demo`.

## Before you open a pull request

```sh
npm test
cd src-tauri
cargo fmt
cargo clippy --all-targets -- -D warnings
```

Two rules matter most: never overwrite or lose a user's file, and treat every name that comes from the phone as untrusted.

## Making a release

1. Set the new version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`, and describe it in `CHANGELOG.md`.
2. Push a tag such as `v0.2.0`. GitHub Actions builds, tests and publishes the DMG.
