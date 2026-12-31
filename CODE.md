# About the code

## Build it

You need [Rust](https://rustup.rs) and, on Windows, the Visual Studio C++ build tools.

    cargo run --release

The FNF add-on is built with `cargo build --release --workspace`, and works when it is next to the game.

`cargo test --release --workspace` runs the tests. Some of them compare against songs and skins that aren't in here. Those pass without doing anything when the files are missing.

Featherkey is made for Windows. It also starts on Linux, but that is only used for testing.

## Where things are

| File | What it does |
|---|---|
| `src/main.rs` | Starts the game and writes down crashes |
| `src/app.rs` | The window, the menu, settings, and what happens in every frame |
| `src/game.rs` | Judging, accuracy, holds, health and mods. No drawing and no sound |
| `src/audio.rs` | Sound, and the clock everything else follows |
| `src/input.rs` | Play keys, read straight from Windows on their own thread |
| `src/gfx.rs` | Sends shapes, pictures and text to the graphics card |
| `src/field.rs` | Draws the lanes, notes and score while you play |
| `src/ui.rs` | Buttons, sliders and switches |
| `src/chart.rs` | Songs, charts and their text format |
| `src/song.rs` | The chart editor |
| `src/edit.rs` | The layout editor (Customize) |
| `src/import.rs`, `src/export.rs` | Songs from and to osu!, Etterna and Quaver, and backups |
| `src/addon.rs` | Asks the FNF add-on to read a mod |
| `src/cast.rs` | Shows songs from FNF mods the way they look there |
| `fnf/` | The FNF add-on, a program of its own: songs, characters and arrows from Friday Night Funkin' mods |
| `src/skin.rs` | Reads skins from all three games |
| `src/forge.rs` | Builds skins, and exports them for osu! |
| `src/flat.rs` | Takes a built skin apart, for the next two |
| `src/to_quaver.rs`, `src/to_etterna.rs` | Export skins for Quaver and Etterna |
| `src/target.rs` | Customize for a skin in another game |
| `src/games.rs` | Finds the other games and puts skins into them |
| `src/history.rs` | Keeps every run |
| `src/scores.rs` | Your runs in the menu, and all of them |
| `src/make.rs` | The skin builder's window, the skin list and the right-click menu |
| `src/peek.rs` | The skin preview when you hover |
| `src/art.rs` | Song backgrounds and banners |
| `src/player.rs` | Your rating, from your runs |
| `src/update.rs` | Finds new versions and installs them |
| `src/msd.rs` | Etterna's difficulty rating |
| `src/rating.rs` | osu! star rating |
| `src/store.rs` | Settings, songs, scores and skins on disk |

## Short names

Some names are short because they are everywhere:

| Name | Means |
|---|---|
| `p` | The `Pen` that draws, or a point |
| `x`, `y`, `w`, `h` | Position and size on screen |
| `t` | A time in seconds, or a text |
| `c` | A lane (column), or a chart |
| `k` | How many keys a chart has |
| `s` | A song, a skin or the settings |
| `l` | A list |
| `o` | What a function gives back |
| `r` | A run |

## Good to know

- All times are in seconds. Distances in the menus are in units that follow the interface size, not pixels.
- `Core` in `src/app.rs` holds everything the game knows while it runs. The other files add their own functions to it.
- Skins keep their own units: osu! is 480 high, Quaver is 1080 high, and Etterna's lanes are 64 wide. `Setup` in `src/skin.rs` says which.
- Run `cargo fmt` before you send changes.
