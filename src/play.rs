//! Battle and Quest roster pack for OpenKumite. Read only the records the fight uses.
use crate::blocks::{dword, parts};
use anyhow::{Context, Result, ensure};
pub fn directory(exe: &[u8]) -> Result<&[u8]> {
    ensure!(exe.starts_with(b"PS-X EXE"), "Expected SLPM-86033");
    // Find the first six-part character pack and verify the entire table.
    let anchor = exe
        .windows(12)
        .position(|x| x == [0x69, 9, 0, 0, 1, 0xd0, 0x61, 0, 0x76, 9, 0, 0])
        .context("unrecognized ALLBIN table revision")?;
    let start = anchor.checked_sub(12 * 8).context("truncated file index")?;
    exe.get(start..start + 1362 * 8).context("short file index")
}
// SLPM-86033 loads the common records for nonzero header IDs and
// indexes the second table by the last header byte. Export only the small
// data arrays consumed by the native reader.
pub fn action_tables(exe: &[u8]) -> Result<Vec<u8>> {
    use crate::action::{HEADERS, PAIRS, TABLE_SIZE};
    let base = dword(exe, 0x18)
        .and_then(|n| n.checked_sub(2048))
        .context("bad EXE load address")?;
    let mut table = Vec::with_capacity(TABLE_SIZE);
    for (address, n) in [(0x800c8b44usize + 8, HEADERS * 8), (0x800c570c, PAIRS * 2)] {
        let start = address.checked_sub(base).context("bad action table base")?;
        table.extend_from_slice(exe.get(start..start + n).context("short action table")?);
    }
    Ok(table)
}

/// [`extract`] from the player's disc.
#[cfg(feature = "disc")]
pub fn from_disc(
    disc: &ok_converter_common::disc::Disc,
    write: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    let mut iso = ok_converter_common::disc::Iso::open(disc.data()?)?;
    let (start, size) = iso
        .find("SLPM_860.33")
        .context("Select a Tobal 2 SLPM-86033 disc")?;
    ensure!(size <= 4 * 1024 * 1024, "Invalid Tobal 2 executable size");
    let exe = iso.read_file(start, size)?;
    let (base, len) = iso.find("ALLBIN.BIN").context("Missing ALLBIN.BIN")?;
    let fetch = |sector: u32, n: u32| {
        ensure!(
            u64::from(sector) * 2048 + u64::from(n) <= u64::from(len),
            "Tobal 2 record outside archive"
        );
        iso.read_file(base.checked_add(sector).context("bad sector")?, n)
    };
    extract(&exe, fetch, write)
}

/// The songs, which are by far the largest part. A disc image without its audio sectors has none: `Ok(false)`.
#[cfg(feature = "disc")]
pub fn songs_from_disc(
    disc: &ok_converter_common::disc::Disc,
    mut write: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<bool> {
    use crate::{sound, xa};
    const CHUNK: usize = 2048;
    let mut iso = ok_converter_common::disc::Iso::open(disc.data()?)?;
    let (start, size) = iso
        .find("SLPM_860.33")
        .context("Select a Tobal 2 SLPM-86033 disc")?;
    let tables = sound::tables(&iso.read_file(start, size)?)?;
    let tables = sound::Tables::read(&tables)?;
    let mut any = false;
    for id in sound::songs(&tables) {
        let song = tables.song(id).context("missing song")?;
        let name = format!("BGM00{}.XA", song.file + 1);
        let (lba, bytes) = iso.find(&name).with_context(|| format!("Missing {name}"))?;
        let end = song.end.min(bytes as usize / 2048);
        let mut data = Vec::with_capacity(end / 8 * xa::SECTOR);
        for from in (0..end).step_by(CHUNK) {
            let raw = iso.raw(u64::from(lba) + from as u64, CHUNK.min(end - from) as u64)?;
            let sectors = raw.as_chunks::<2352>().0.iter().skip(song.channel);
            data.extend(sectors.step_by(8).filter_map(|s| xa::groups(s)).flatten());
        }
        if !data.is_empty() {
            write(&sound::song_file(id), &data)?;
            any = true;
        }
    }
    Ok(any)
}

/// The movies, each as `movie::pictures_file` and `movie::sound_file`.
#[cfg(feature = "disc")]
pub fn movies_from_disc(
    disc: &ok_converter_common::disc::Disc,
    mut write: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    use crate::movie::{self, NAMES};
    const CHUNK: usize = 2048;
    let mut iso = ok_converter_common::disc::Iso::open(disc.data()?)?;
    for (id, name) in NAMES.iter().enumerate() {
        let file = format!("{name}.STR");
        let (lba, bytes) = iso.find(&file).with_context(|| format!("Missing {file}"))?;
        let end = bytes as usize / 2048;
        let mut movie = movie::Reader::default();
        for from in (0..end).step_by(CHUNK) {
            let raw = iso.raw(u64::from(lba) + from as u64, CHUNK.min(end - from) as u64)?;
            for sector in raw.as_chunks::<2352>().0 {
                movie.push(sector).with_context(|| file.clone())?;
            }
        }
        let (pictures, sound) = movie.finish().with_context(|| file.clone())?;
        write(&movie::pictures_file(id), &pictures)?;
        if !sound.is_empty() {
            write(&movie::sound_file(id), &sound)?;
        }
    }
    Ok(())
}

/// Poses at the end of a match that fighters share, actions from 0x8c00 on: how they lose, and how creatures win.
pub const POSES: usize = 674;
/// The model of what Oliems throws.
const BLADE: usize = 1087;

/// Fetch takes an ALLBIN sector and byte count. Keep the same relative
/// names as the desktop archive export so both layouts work unchanged.
pub fn extract(
    exe: &[u8],
    mut fetch: impl FnMut(u32, u32) -> Result<Vec<u8>>,
    mut write: impl FnMut(&str, &[u8]) -> Result<()>,
) -> Result<()> {
    let rows = directory(exe)?;
    if let Some(text) = crate::quest::prologue(exe) {
        write(crate::quest::INTRO, text.as_bytes())?;
    }
    write("parts/actions.bin", &action_tables(exe)?)?;
    write(crate::sound::FILE, &crate::sound::tables(exe)?)?;
    for source in crate::sound::sources() {
        let [header, body] = source.records().map(|id| -> Result<_> {
            let row = &rows[id * 8..][..8];
            let size = (dword(row, 4).unwrap() >> 8) as u32;
            ensure!((1..=1024 * 1024).contains(&size), "unexpected sound {id}");
            Ok((id, fetch(dword(row, 0).unwrap() as u32, size)?))
        });
        let (header, body) = (header?, body?);
        crate::sound::Bank::read(&header.1, &body.1)
            .with_context(|| format!("sound bank {}", header.0))?;
        for (id, data) in [header, body] {
            write(&format!("raw/{id:04}.bin"), &data)?;
        }
    }
    write(crate::font::FILE, &crate::font::extract(exe)?)?;
    write(crate::staff::FILE, &crate::staff::extract(exe)?)?;
    write(crate::staff::TIMES_FILE, &crate::staff::extract_times(exe)?)?;
    write(crate::bodies::FILE, &crate::bodies::extract(exe)?)?;
    write(crate::reaction::FILE, &crate::reaction::extract(exe)?)?;
    write(crate::cpu::FILE, &crate::cpu::extract(exe)?)?;
    write(crate::rules::FILE, &crate::rules::extract(exe)?)?;
    let catalog = crate::roster::catalog(exe)?;
    write(crate::roster::CATALOG_FILE, &catalog)?;
    let actors = crate::roster::parse(&catalog)?
        .into_iter()
        .flat_map(|fighter| {
            let finer = fighter
                .models
                .into_iter()
                .filter_map(crate::roster::finer)
                .map(|id| (id, 1));
            [
                (fighter.models[0], 1),
                (fighter.models[1], 1),
                (usize::from(fighter.bank), 2),
            ]
            .into_iter()
            .chain(finer)
        })
        .collect::<std::collections::BTreeSet<_>>();
    let common = [
        (4usize, 0),
        (908, 2), // shared Quest actions in the 0x8e00 range
        (POSES, 6),
        (1108, 0),
        (crate::quest::DIALOGUE, 0),
        (BLADE, 0),
        (1089, 0),
        (1093, 0),
        (1097, 0),
        (1100, 0),
        (crate::items::RECORD, 0),
        (crate::shots::RECORD, 0),
        (crate::score::RECORD, 11),
        (crate::staff::RECORD, 0),
        (crate::staff::LETTERS, 0),
        (crate::staff::PROLOGUE, 0),
        (crate::staff::TIMES, 0),
    ];
    for (id, kind) in common
        .into_iter()
        .chain(actors)
        .chain(
            (0..crate::roster::QUEST_START)
                .filter_map(crate::sound::boasts)
                .flatten()
                .map(|id| (id, 0)),
        )
        .chain(
            (0..crate::roster::QUEST_START)
                .filter_map(crate::roster::victory)
                .map(|id| (id, 7)),
        )
        .chain(crate::quest::RECORDS.map(|id| (id, 4)))
        .chain(crate::replay::BATTLE_ARENAS.map(|i| (i, 3)))
    {
        let row = &rows[id * 8..][..8];
        let sector = dword(row, 0).unwrap() as u32;
        let size = (dword(row, 4).unwrap() >> 8) as u32;
        ensure!(
            row[4] == kind && (1..=1024 * 1024).contains(&size),
            "unexpected Tobal 2 resource {id}"
        );
        let data = fetch(sector, size)?;
        ensure!(data.len() == size as usize, "truncated resource {id}");
        if kind == 4 || id == crate::quest::DIALOGUE {
            crate::quest::check(id, &data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if id == crate::items::RECORD {
            write(crate::items::FILE, &crate::items::extract(exe, &data)?)?;
        } else if id == crate::shots::RECORD {
            crate::shots::Shots::read(&data)?;
            write(crate::shots::FILE, &data)?;
        } else if id == 1108 {
            for demo in crate::replay::read(&data)? {
                ensure!(
                    crate::replay::BATTLE_ARENAS.contains(&demo.arena),
                    "unavailable demo stage"
                );
                demo.pads()?;
            }
            write(crate::replay::FILE, &data)?;
        } else if id == crate::staff::RECORD {
            crate::staff::Roll::read(&crate::staff::extract(exe)?, &data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if id == crate::staff::LETTERS {
            crate::staff::letters(&data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if id == crate::staff::TIMES {
            crate::staff::Big::read(&crate::staff::extract_times(exe)?, &data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if id == crate::staff::PROLOGUE {
            crate::staff::prologue(&data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if id == crate::score::RECORD {
            crate::score::check(&data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if (1271..1320).contains(&id) {
            crate::sound::boast(&data, 48_000).with_context(|| format!("voice {id}"))?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if id == BLADE {
            let blade = *parts(&data).first().context("missing blade")?;
            ensure!(
                crate::geometry::Geometry::tool(blade).is_some(),
                "invalid blade"
            );
            write(&format!("parts/{id:04}_000.bin"), blade)?;
        } else if matches!(id, 1089 | 1093 | 1097 | 1100) {
            crate::vram::Vram::default().hud(id, &data)?;
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else if kind == 3 {
            let blocks = parts(&data);
            ensure!(
                crate::geometry::Geometry::arena(&blocks).is_some(),
                "missing arena {id}"
            );
            write(&format!("raw/{id:04}.bin"), &data)?;
        } else {
            let blocks = parts(&data);
            ensure!(blocks.len() >= 3, "missing blocks in {id}");
            if kind == 1 {
                let stats = blocks.get(4).context("missing fighter stats")?;
                let model = crate::rle::decode(blocks[0])?;
                crate::roster::Stats::read(stats, &model)
                    .with_context(|| format!("fighter {id}"))?;
                write(&crate::roster::stats_file(id), stats)?;
            }
            for (j, b) in blocks.iter().take(3).enumerate() {
                // Models are a mesh, a coarser one for the shadow, and a texture.
                // Shared actions have no fighter command table, only a directory
                // and tracks.
                if (matches!(id, 4 | 908 | POSES) || kind == 7) && j == 0 {
                    continue;
                }
                let name = format!("parts/{id:04}_{j:03}.bin");
                if kind == 1 {
                    let decoded = crate::rle::decode(b)?;
                    if j < 2 {
                        ensure!(
                            crate::geometry::Geometry::fighter(&decoded).is_some(),
                            "invalid fighter {id}"
                        );
                    }
                    write(&name, &decoded)?;
                } else {
                    if j == 2 {
                        crate::motion::Bank::read(b)?;
                    }
                    write(&name, b)?;
                }
            }
        }
    }
    let mut faces = std::collections::BTreeMap::new();
    for id in crate::face::records() {
        let row = &rows[id * 8..][..8];
        let size = (dword(row, 4).unwrap() >> 8) as u32;
        ensure!(
            (1..=2 * 1024 * 1024).contains(&size),
            "unexpected face {id}"
        );
        let packed = crate::face::pack(&fetch(dword(row, 0).unwrap() as u32, size)?)
            .with_context(|| format!("face {id}"))?;
        // (that of the second costume is often the same, and then not kept)
        if id % 8 < 4 {
            write(&crate::face::file(id), &packed)?;
            faces.insert(id, packed);
        } else if faces.get(&(id - 4)) != Some(&packed) {
            write(&crate::face::file(id), &packed)?;
        }
    }
    write(
        "manifest.json",
        br#"{"format":1,"pack":"tobal2","disc":"SLPM-86033"}"#,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unrelated_executables_cannot_create_packs() {
        assert!(extract(b"PS-X EXE", |_, _| panic!(), |_, _| panic!()).is_err());
    }

    #[cfg(feature = "cli")]
    #[test]
    #[ignore = "needs OK_TOBAL2_CUE and OK_TOBAL2_EXPORT"]
    fn pack_matches_gallery() -> Result<()> {
        use ok_converter_common::disc::{Disc, Iso};
        let root =
            std::path::PathBuf::from(std::env::var_os("OK_TOBAL2_EXPORT").context("export")?);
        let disc = Disc::open_path(&std::path::PathBuf::from(
            std::env::var_os("OK_TOBAL2_CUE").context("cue")?,
        ))?;
        let mut iso = Iso::open(disc.data()?)?;
        let (l, n) = iso.find("SLPM_860.33").context("exe")?;
        let exe = iso.read_file(l, n)?;
        let (l, _) = iso.find("ALLBIN.BIN").context("archive")?;
        let packed = action_tables(&exe)?;
        let tables = crate::action::Tables::read(&packed)?;
        let shared = std::fs::read(root.join("parts/0004_001.bin"))?;
        let common = crate::action::Directory::read(&shared, 768)?;
        for id in common.ids() {
            common.action(id, &tables)?;
        }
        let mut files = std::collections::BTreeSet::new();
        let mut reads = 0;
        let mut demo_arenas = std::collections::BTreeSet::new();
        extract(
            &exe,
            |sector, size| {
                reads += 1;
                iso.read_file(l + sector, size)
            },
            |key, data| {
                if key == crate::roster::CATALOG_FILE {
                    let actors = crate::roster::parse(data)?;
                    assert_eq!(actors.len(), 200);
                    assert_eq!(actors[15].name, "DOG");
                    assert_eq!(actors[199].name, "BERSERKER");
                    assert_eq!(
                        actors
                            .iter()
                            .flat_map(|a| a.models)
                            .collect::<std::collections::BTreeSet<_>>()
                            .len(),
                        215
                    );
                } else if key == crate::quest::INTRO {
                    assert_eq!(std::str::from_utf8(data)?.lines().count(), 23);
                } else if key.starts_with("faces/") {
                    assert!(!crate::face::Film::read(data)?.is_empty(), "{key}");
                } else if ![
                    "manifest.json",
                    crate::sound::FILE,
                    crate::font::FILE,
                    crate::bodies::FILE,
                    crate::cpu::FILE,
                    crate::rules::FILE,
                    crate::items::FILE,
                ]
                .contains(&key)
                {
                    assert_eq!(std::fs::read(root.join(key))?.as_slice(), data, "{key}");
                }
                if crate::roster::STARTERS
                    .iter()
                    .flat_map(|s| s.models)
                    .any(|m| key == format!("parts/{m:04}_000.bin"))
                {
                    let (_, mesh) =
                        crate::geometry::Geometry::fighter(data).context("fighter mesh")?;
                    for f in &mesh.faces {
                        assert!(
                            f.color.is_some()
                                || f.indices()
                                    .iter()
                                    .all(|&i| mesh.vertices[i].color.is_some()),
                            "{key} packet {}",
                            f.opcode
                        );
                    }
                }
                if key == crate::reaction::FILE {
                    use sha2::{Digest, Sha256};
                    assert_eq!(
                        Sha256::digest(data)
                            .iter()
                            .map(|b| format!("{b:02x}"))
                            .collect::<String>(),
                        "789e913053fec0edb2abf7396859826518a72dcf03cb8f570aea894b0ed0bfb5"
                    );
                }
                if key == crate::replay::FILE {
                    demo_arenas.extend(crate::replay::read(data)?.iter().map(|demo| demo.arena));
                }
                assert!(files.insert(key.to_owned()), "duplicate pack file {key}");
                Ok(())
            },
        )?;
        assert_eq!(reads, 593 + 90 + 24 + 48 + 13 + 1 + 80 + 4);
        assert_eq!(
            files.len(),
            1216 + 94
                + 1
                + 2 * 215
                + 24 * 4
                + 48
                + 13 * 2
                + usize::from(crate::quest::prologue(&exe).is_some())
                // (seven of the second costume differ)
                + 40 + 7
                // (the staff, the letters, where these are and the prologue, and those of the best times)
                + 4 + 2
        );
        assert_eq!(demo_arenas.len(), 15);
        for id in crate::replay::ARENAS {
            assert_eq!(
                files.contains(&format!("raw/{id:04}.bin")),
                demo_arenas.contains(&id)
            );
        }
        for id in [4, 908, POSES].into_iter().chain(909..922) {
            assert!(!files.contains(&format!("parts/{id:04}_000.bin")));
        }
        Ok(())
    }
}
