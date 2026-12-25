# OpenKumite Tobal 2 converter

Extract resources from your own PlayStation Tobal 2 disc and inspect them in an offline HTML5 gallery. The gallery runs directly from the export directory. This repository contains the converter and viewer only. It includes no disc content or playable game.

## OpenKumite match pack

The portable Rust API `play::extract` reads your local
SLPM-86033 disc and writes 1,911 files, plus the opening speech in
`parts/prologue.txt` when detected on the English v1.01b disc. The catalog in `parts/roster.bin`
maps the roster to the disc's names, 215 battle meshes and 200 move banks.
The pack also includes the common and Quest action banks, the HUD, title and
portrait atlases, the 15 battle environments and the original demo inputs.
Quest uses 51 sets of texture, object and map records and the dialogue bank.
The portable reader exposes each floor, tile placements, model geometry and
English lines. The disc files stay on the player’s device.
`parts/items.bin` has the 85 models of these items: potions, gems, food and what can be thrown, with a color at every corner.
`parts/quest.bin` has the 117 items of Quest with prices, amounts and the damage they do when thrown, the life, levels, speed and drops of its opponents,
who is on each floor of the seven generated dungeons, and the doors between all maps (`rules` in the library).
The 1 KiB file `parts/reactions.bin` maps grounded hits to shared motion IDs.
`parts/bodies.bin` has the spheres a body is hit on and strikes with, for 40 builds
and 70 kinds of strikes. `parts/fonts.bin` has the letters of the game's own messages.
`sound/tables.bin` says which effect, voice or step belongs to which command of a move
and which song to which arena. The sound banks are next to it.
`raw/0933.bin` has the short music of the menus and of the end of a match as notes, and `score::Player` plays them with
the instruments of the common bank.
For the scene after a match there are the finer meshes of 12 fighters, what they say in `raw/1271.bin` and on,
the poses 13 fighters win with in records 909 to 921,
and in record 674 those the creatures win and everybody loses with.
`cpu/tables.bin` has the lists of pads the computer's fighters press, and their odds for
13 opponents on three levels.
The full gallery keeps the other environments, including the texture-only background at 638.
The game's stage number 8 refers to archive entry 653.

The portable `replay::read` reader checks all 14 demo groups in record 1108.
For each recording, `Demo::pads` produces both digital controller words at
each tick. The local disc test compares the combined 156,656 frames against
the output of the PlayStation reader. Only its digest is stored in the test.
The original demo data stays in your local export.

The first ten entries follow character select order. The next five are
bosses, followed by the 185 numbered Quest entries. The executable has
201 named slots. DMX has an empty mesh and no playable slot. White Dog
and Black Chocobo are separate entries. Progress belongs to the game
save. Extracting a character never marks it unlocked.

Reconvert earlier packs or full exports to include the catalog. The
compact pack omits the gallery, unrelated assets and executable code.
It needs no FFmpeg or desktop filesystem.

The mesh reader exposes RGB values on smooth vertices and flat faces.
Flat packets select a color from a shared group until the draw list advances
the palette offset. Texture mapping is independent of these colors. The native match also uses
actor normals, stage corner colors and the original texture page and palette
coordinates. For example, Chuji and Epon use battle models in records 13 and 19
for the first costumes. The higher-detail variants in 14 and 20 are
for the winner of a match, whom the camera comes near to.

To check the pack against your own export, set `OK_TOBAL2_CUE` to the CUE
path and `OK_TOBAL2_EXPORT` to the export directory, then run
`cargo test --locked -- --include-ignored`. This checks the match assets
byte for byte, including color coverage for both fighter meshes.

## Quick start

Install stable Rust and FFmpeg with the PSX STR demuxer, H.264 (libx264) and AAC encoders. Keep the CUE and its BIN tracks together. Choose a new or empty output directory.

```sh
cargo run --locked --release -- "/path/to/Tobal 2.cue" out
```

Open **out/index.html** in a modern browser. No server or internet connection is needed to browse. A raw BIN or a folder containing one CUE also works. Use a full Mode 2 image with audio sectors for music and movies. The tested edition is the English v1.01b patch of SLPM-86033. Other revisions are unverified.

| Option | What it does |
| --- | --- |
| `--archive-only` | Extract ALLBIN resources and skip XA and STR streams. No FFmpeg required. |
| `--raw-movies` | Export the original STR sectors in place of MP4 previews. No FFmpeg required. |
| `--refresh-gallery out` | Refresh the HTML, CSS and JavaScript from an existing manifest without rereading the disc. |

For example, after changing the gallery source, run `cargo run --locked --release -- --refresh-gallery out`. A failed conversion may leave partial results. Choose a fresh output directory when retrying.

## Browse the archive

Search by name or record number and switch on **Previews only** to hide binary-only entries. Select a fighter or arena to inspect a mesh, change variants, view textures and save OBJ or original resources. Drag to rotate, scroll to zoom and double-click to reset. Focus the canvas for arrow-key rotation and plus/minus zoom. Escape closes the detail view.

The following counts come from the tested disc. Slots, bundles and distinct fighters are different counts.

| Resource | Coverage |
| --- | --- |
| Archive | 1,362 indexed records, unindexed sector ranges and nested blocks. The first four model blocks are decompressed when present. |
| Characters | 201 named slots. 200 link to geometry. The DMX entry references a placeholder. The first 15 slots have two outfit sets. |
| Models | 500 bundles, including variants and empty detail levels. 309 have a mesh preview. |
| Arenas | 28 bundles with texture sheets. 22 also have a geometry preview. |
| Images | 2,937 PNG files from TIMs and VRAM uploads, including palette variants. |
| Music and sound | 24 XA streams as FLAC and 932 VAG or VAB samples as WAV. VAG uses the header rate. VAB previews use 22,050 Hz without instrument pitch or envelopes. |
| Movies | 18 STR clips converted to MP4 at 15 or 30 fps with audio. |
| Motion, effects and sequences | 262 motion banks contain 11,928 clips. The gallery shows clip counts, raw blocks, group 4 texture previews and sequence files. Group 4 contains mixed resources. Their exact purpose is still being identified. |

| Moves | 215 GLB files, one for each battle model, with every move of its fighter. |

**Preview limits.** The still previews of fighters use untextured geometry and an estimated neutral pose. Attachments and nonhuman rigs can be misaligned there, but not in the moves. Stage chunks may be incomplete. Arena faces with unresolved textures use gray shading. Palette pairing for separate character uploads uses recorded order. There is no battle effect playback yet, and the gallery does not play the music sequences.

## Moves as GLB

Open a fighter under **Characters** to play its moves, frame by frame or at a quarter of the speed, and to save them.
The files are `motions/NNNN.glb`, where NNNN is the number of the battle model. The first 15 fighters have two, one for
each costume. They are glTF 2.0 with everything inside, so Blender, three.js, Godot and others can open them.

- The mesh has its textures and colors, and stands on the floor facing +Z. A unit of the disc is a millimetre, which
  makes most fighters about 1.7 m tall.
- Every joint of the game is a node with a name. Those called `skin.NN` are where the mesh hangs between two others.
- `stance` is how the fighter stands. It is also the rest pose. `move NNNN` is the action with that number, and
  actions that play the same clip are there once. `extras` has the flags and phase markers of the action.
- There is a key for each frame of the game, 60 of them in a second. A move goes over the floor as it does in the game.
- Moves that everybody shares, such as steps, guards and falls, are in `0013.glb` (Chuji). Those only creatures share
  are with the first fighter of the Quest.

The poses come from the same rules the game uses for its limbs, tails and necks. What depends on the fight is left out:
heads look straight ahead, and nobody is pushed. Throws are played by one fighter at a time. The files need about
300 MB, and the copies the gallery plays (`motions/NNNN.js`) another 200 MB. `rig` in the library gives the same poses
to other programs. It needs the feature of that name.

## Native geometry reader

The portable Rust library and gallery use the same draw lists. Use
`geometry::Geometry::fighter` on the unpacked first model block. It returns
the limb dimensions and the local vertices, with the matrix selector for
each vertex. An animation system supplies the actual transforms. No estimated
stance or preview axis conversion is applied by this reader.

Use `geometry::Geometry::arena` on the blocks returned by `blocks::parts`
for an arena record. It reads the supported layers of the main stage and
the separate scenery directory. Unsupported layers and malformed objects
are skipped. The first scenery offset is also the size of that directory.
Including its entry restores the missing perimeter object in 12 previews
on the tested disc.

Each face preserves draw order, repeated corners, opcode and original packet
bytes. The caller can associate UVs and colors with their original corners.
Only the gallery and OBJ exporter remove repeated corners when building preview polygons. Existing
exports already contain the source blocks. Regenerate the gallery from the
disc to update previously exported OBJ and JavaScript models.

## Arena textures

The portable `texture` module scans TIM images, decodes pixels to RGBA and
matches draw packets to the original texture page and palette. The
`resolve` function returns the image index, palette number and corner UVs
in image pixels. The gallery loads the same local PNGs as the image browser.
It works directly from a file URL. Earlier models without UVs remain viewable.
Regenerate the export to add texture mappings to earlier previews.

On the tested SLPM-86033 disc, 19 of 22 arena meshes have texture matches
and 13 have matches for every exported face. Arena 632 has 272 mapped faces.
The gallery uses an orthographic camera and static geometry. Lighting, skies
and animated effects still need game-specific playback. OBJ downloads contain
geometry only.

## Opening attacks

Use `attacks::Attacks::read` on the unpacked first block of a fighter motion
bank, such as `parts/0616_000.bin`. The block contains two sets of five
ordinary attack rows, each with five opponent-relative variants. Repeated
IDs are meaningful. The reader returns the action ID for a selected row.
The caller still needs to recognize the input and determine the state.

The local reference test checks 100 choices across banks 616 and 618
against the action IDs selected by the PS1 routine in SLPM-86033
English v1.01b. It feeds isolated attack inputs with no combo or special
state, then resolves each returned ID to an action and motion clip.
It excludes holds, special moves, follow-ups and contact resolution.

```sh
OK_TOBAL2_EXPORT=/path/to/export cargo test --locked --no-default-features --lib -- --include-ignored
```

## Native motion reader

The Rust library can read the motion data in existing exports. With default features disabled the reader builds for desktop, browser WebAssembly and Android without the disc reader, media tools or gallery. The CLI validates every clip during conversion and adds `motion.bank` and `motion.end_ticks` to the corresponding manifest items. End ticks are inclusive and start at zero. A header with a frame count of 62 ends at tick 61. Three entries on the tested disc (704–706) are empty banks.

```rust
use ok_tobal2_converter::motion::Bank;

fn inspect(bytes: &[u8]) -> anyhow::Result<()> {
    let bank = Bank::read(bytes)?;
    for index in 0..bank.count() {
        let clip = bank.clip(index)?;
        for channel in &clip.tracks {
            for i in 0..channel.key_count() {
                if let Some(key) = channel.key(i) {
                    println!("{} {} {}", channel.mode(), key.tick, key.value);
                }
            }
        }
    }
    Ok(())
}
```

Pass the bytes of the third block, for example `parts/0616_002.bin`. The bank and its clips borrow the input. Modes 0–3 have no stored keys. Mode 4 contains one signed value. Modes 5–7 have an initial key, intermediate ticks and an end key. Mode 7 keeps both signed values at each key. The reader preserves channel modes and trailing words. `motion::sample` gives all channels at one tick, rounded as the PlayStation does. `rig` places the joints with them.

### Linking actions to clips

`action::Directory` reads the second block of a motion bank. The first action
ID is one past the base ID, and the final descriptor closes the last byte
range. For each action the reader exposes the zero-based motion index,
flags, three raw phase markers, a two-byte table entry and the original
script slice. An action can use a shared header even when its own script
is empty. The engine applies the one-based phase markers at runtime.

A new conversion writes `parts/actions.bin` with the shared header and pair
tables from the supplied executable. Profiles in the manifest include
`motion.actions`, `motion.first_id` and `motion.tables`. Earlier exports
remain suitable for motion sampling. Rerun with `--archive-only` into a fresh
folder to obtain the action tables.

## Export layout

`manifest.json` contains the catalog, counts and relative paths. `catalog.js` carries the same data for browsers opening local files. Archive entries include an ID, group, byte offset in ALLBIN, byte length and links to subresources. A character's `models` list retains repeated slots so consumers can distinguish shared references. The original binary stays in `raw/` even when a preview is available. Derived files go to `parts/`, `models/`, `motions/`, `images/`, `music/`, `movies/` and `sfx/`.

Keep your disc and exports local. The default `out/` and Cargo's `target/` are ignored by Git.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
node --check gallery/gallery.js
node --check gallery/motion.js
```

The tests use synthetic data. Disc access and decoding use the pinned [OpenKumite converter common library](https://github.com/openkumite/ok_converter_common).

## License

The [MIT license](LICENSE) covers the converter code. It grants no rights to the game, its disc contents or extracted resources.
