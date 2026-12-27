# Map Art Generator, Rust version

The same app as the [JavaScript version](../javascript), rebuilt in Rust to use less memory. It is a normal Windows window, without a browser inside.

![The Rust app with a finished map](../docs/rust.png)

**Run it:** get `MapArtGenerator-Rust.exe` from the [Releases page](../../../releases/latest) and double-click it. Nothing is installed. It is not signed, so Windows may warn you the first time:
"More info", then "Run anyway".

- Projects (`.mapart.json`) and exported presets work in both apps.
- Settings are kept separately, in `%APPDATA%\map-art-generator-rust`. Delete that folder to start fresh.
- The first start fetches the real block pictures straight from Mojang (0.5 MB, once), with the `curl` that comes with Windows. Without
  internet you see drawings. Nothing else in the app uses the internet.
- For using the files in Minecraft, see the [main README](../README.md).

## Differences from the JavaScript version

- Pictures are scaled by the app instead of by a browser, so a few pixels of a map can come out differently. From the same pixels, both
  apps make identical files.
- Screen readers cannot read this window.

## Rebuild it

You need Rust from [rustup.rs](https://rustup.rs), and the `javascript` folder next to this one. In PowerShell, in this folder: `powershell -ExecutionPolicy Bypass -File build.ps1`. It runs the tests first.

It reads these from the `javascript` folder: `src/blocks.json` (the block list), `src/mojang-textures.json` (where the textures sit in
Mojang's file), `src/examples` (the example pictures) and `build/icon.png`.

`tests/golden.json` holds fingerprints of what the JavaScript version makes for 132 different settings. After changing that version's rules or
block list, renew it from the main folder with `node rust/tests/make-golden.mjs`.

## Credits

Drawn with egui and egui_software_backend. Also uses image, flate2, serde_json, base64, rfd and arboard. All are MIT or Apache-2.0 licensed.
Not approved by or associated with Mojang or Microsoft.
