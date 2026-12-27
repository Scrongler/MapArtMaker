# Map Art Generator, JavaScript version

The website, and the Windows app that shows the same page in its own window. Written in TypeScript, with Vite and Electron.
What the app does and how to use its files is in the [main README](../README.md).

## Build it

You need [Node.js](https://nodejs.org) 26 or newer. In PowerShell, in this folder:

```powershell
npm.cmd install
npm.cmd test
npm.cmd run build
npm.cmd run exe
```

- `install` downloads the build tools (only needed once).
- `test` checks that the preview, materials list and files agree.
- `run build` makes the website: `dist/index.html`, one file that also works by double-clicking it.
- `run exe` makes the website and `release/MapArtGenerator-JavaScript.exe`. The first time, it downloads Electron (about 150 MB).

## Publish it as a website

Upload `dist/index.html` to any static host. For GitHub Pages, put it in a repository as `index.html`, then turn on Pages in that
repository's settings.

## Folders

| Folder | Contents |
|---|---|
| `src` | The app. `main.ts` is the page, `worker.ts` does the slow work, `quantize.ts` picks colors, `build.ts` makes blocks, `export.ts` writes files |
| `electron` | The window of the Windows app |
| `test` | Automatic tests, with their own readers for the saved files |
| `tools` | Scripts that read the block data from Mojang's files. Only needed when Minecraft updates |
| `data/raw` | What those scripts read, used by the tests |
