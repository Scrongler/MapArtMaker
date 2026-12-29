# Map Art Generator

Turns a picture into Minecraft Java map art you can build. Your pictures never leave your computer.

![The app with the original picture on the left and the finished map on the right](docs/javascript.png)

## Download

Get it from the [Releases page](../../releases/latest). Both do the same job, so pick one:

| File | What it is | Size | Memory |
|---|---|---|---|
| `MapArtGenerator-Rust.exe` | Windows app written in Rust | 7 MB | about 50 MB |
| `MapArtGenerator-Website.html` | One page that works in any browser | 0.6 MB | |

Nothing is installed. The Windows app is not signed, so Windows may warn you the first time: "More info", then "Run anyway".

There was also a JavaScript Windows app, the website in a window of its own. Version 1.4.1 was its last; it is still on the Releases page.

## What it does

- Works for Java 26.1 to 26.4.1 and every 1.21 release (1.21 to 1.21.11).
- Saves `.litematic`, `.nbt`, map files (`.dat`) and a preview picture.
- Flat or staircased builds, up to 256 maps at once, with a height limit if you want one.
- Shows how high the build gets, and warns you above 100 blocks.
- Compares six dithering and color settings side by side, and shows live what the dither strength does.
- Block presets, such as survival friendly and no gravity blocks. Save your own and share them as a file.
- Lists all materials, with stacks, shulker boxes and chests. Tick a block and its spots fill in on a progress picture.
- Paint: click or drag on the map to change blocks, with a brush of 1, 3 or 5 blocks wide. Hold Alt and click to take the block under the pointer.
- Swap one block for another everywhere, and see the map first.
- Remove rare blocks: the ones used only a few times get the closest color the map already uses, so there are fewer kinds to collect.
- Click a block's picture in the materials list to light up its spots on the map.
- Undo and redo, also with Ctrl+Z and Ctrl+Y.
- Type how many of each block you have, and the list shows what is missing.
- Shows the build one 16 × 16 section at a time, with the blocks it needs, and remembers which sections are finished.
- Previews the map by day, at sunset, at night, by torch light and in a glow item frame.
- Point at a block to see how many the map needs.
- Light and dark theme, five accent colors and four backgrounds.
- Works out the coordinates to build at.

![One section of the build, with its place on the map and the blocks it needs](docs/build.png)

## What is in this repository

| Folder | Contents |
|---|---|
| [`javascript`](javascript) | The website, and the code of the ended JavaScript Windows app |
| [`rust`](rust) | The Rust Windows app |
| [`docs`](docs) | Pictures for this page |

Keep both folders together: the Rust app reads the block list, icon and example pictures from `javascript`. Each folder's README
explains how to build it.

## Use the files in Minecraft

Always pick the version you play: newer files can lose blocks in an older game. The **Build guide** in the app works out all
coordinates for you. In short:

**Where to build.** The top edge of the picture is north. The build is 128 blocks per map from west to east, and 128 per map
plus one extra row from north to south. Put the north-west corner of the **map** (the row after the extra one) at
x = 128 × i - 64 and z = 128 × j - 64, for any whole numbers i and j. The extra north row is then at z - 1.

**`.litematic`** goes in `.minecraft/schematics`. Load it with the Litematica mod.

**`.nbt`** is a vanilla structure file. It is too big for a structure block, which stops at 48 blocks.

**One file per map (ZIP).** Files are named by row and column. Place row r, column c 128 × (c - 1) blocks east and 128 × (r - 1) blocks
south of the first file, and at the **same height**. Each file starts with a copy of the last row of the map above it, with the same
blocks at the same heights. The files overlap by that one row on purpose, so nothing gets damaged and every map also has the right
colors when built alone.

**Map files (`.dat`)** are for worlds and servers you control. Back up the world first, and stop it before copying.

- 26.1 and newer: `5.dat` goes in the world's `data/minecraft/maps` folder.
- Older: `map_5.dat` goes in the world's `data` folder.
- "First map number" sets where numbering starts. A file with a number that is already in use **replaces that map**.
- In the game, `/give @s filled_map[map_id=5]` gives you the map.

Before a big build, try a small one first.

## Blocks left out on purpose

- Water: it flows away.
- Ice, TNT, live coral, pistons, observers, plain dirt, infested blocks, copper that rusts: they melt, explode, die, move or change color.
- Containers and other blocks that store data, blocks you cannot collect in survival, and pale moss carpet, which grows up nearby blocks.
- Stairs, walls, fences and plants.

## Internet use

The app gets the real block textures straight from Mojang (about half a megabyte) and keeps them. Mojang sees your internet address,
as with any download, but nothing about your picture. Without internet, the block icons are drawings, or you can choose the game file
(.jar) from your own Minecraft.

## Credits

- Map colors, shading and block data were read from Mojang's official game files with the scripts in `javascript/tools`. No texture
  files are part of this project; `javascript/src/mojang-textures.json` only lists where each picture sits in Mojang's own file.
- The `.litematic` layout follows the source of [Litematica](https://github.com/maruohon/litematica) (LGPL-3.0). The choice of options
  was inspired by [MapartCraft](https://github.com/rebane2001/mapartcraft) (GPL-3.0). No code, textures or data from either is used.
- The example pictures are screenshots of our own game.

## License

The code is under the [MIT license](LICENSE). It does not cover Minecraft itself, or what the screenshots and block data show of it: that
belongs to Mojang.

The apps contain open-source parts made by others. Their licenses are in `MapArtGenerator-Licenses.zip` on the Releases page.

NOT AN OFFICIAL MINECRAFT PRODUCT. NOT APPROVED BY OR ASSOCIATED WITH MOJANG OR MICROSOFT.
