use crate::{pack, rle};
use anyhow::{Context, Result, ensure};
use ok_tobal2_converter::{media, texture};
use serde_json::{Value, json};
use std::{fs, path::Path};
fn wave(
    out: &Path,
    items: &mut Vec<Value>,
    name: String,
    file: String,
    rate: u32,
    data: &[u8],
    id: usize,
) -> Result<()> {
    let samples = media::spu(data);
    if samples.is_empty() {
        return Ok(());
    }
    fs::write(out.join(&file), media::wav(&samples, rate))?;
    items.push(json!({"type":"SFX","name":name,"file":file,"id":id,"detail":format!("{:.2} s · {rate} Hz",samples.len()as f32/rate as f32)}));
    Ok(())
}
fn bank(
    out: &Path,
    items: &mut Vec<Value>,
    vh: &[u8],
    vb: &[u8],
    id: usize,
    n: usize,
) -> Result<()> {
    let ranges =
        media::sample_ranges(vh, vb.len()).with_context(|| format!("invalid VAB {id}/{n}"))?;
    for (k, range) in ranges.into_iter().enumerate() {
        wave(
            out,
            items,
            format!("Bank {id:04}.{n:02} / {:03}", k + 1),
            format!("sfx/bank_{id:04}_{n:02}_{k:03}.wav"),
            22050,
            &vb[range],
            id,
        )?;
    }
    Ok(())
}
fn images(
    out: &Path,
    items: &mut Vec<Value>,
    textures: &[(usize, texture::Texture)],
    id: usize,
) -> Result<Vec<String>> {
    let mut result = vec![];
    for (offset, t) in textures {
        let mut paths = vec![];
        for pal in 0..t.palettes {
            let path = format!("images/tim_{id:04}_{offset:06x}_{pal:02}.png");
            let image = t.image(pal).context("missing TIM palette")?;
            image.save(out.join(&path))?;
            paths.push(path);
        }
        result.push(paths[0].clone());
        items.push(json!({"type":"Images","name":format!("TIM {id:04} / {offset:06X}"),"file":paths[0],"images":paths,"detail":format!("{} × {} · {} palettes",t.width,t.height,t.palettes),"id":id,"offset":offset}));
    }
    Ok(result)
}
fn upload_images(
    out: &Path,
    items: &mut Vec<Value>,
    previews: &mut Vec<String>,
    data: &[u8],
    id: usize,
    prefix: &str,
) -> Result<()> {
    if let Some(textures) = texture::uploads(data) {
        for (k, (x, y, t)) in textures.into_iter().enumerate() {
            let png = format!("images/{prefix}_{id:04}_{k:02}.png");
            t.image(0)
                .context("invalid texture")?
                .save(out.join(&png))?;
            previews.push(png.clone());
            items.push(json!({"type":"Images","name":format!("VRAM {id:04} / {k:02}"),"file":png,"id":id,"detail":format!("{} × {} · VRAM {x}, {y}",t.width,t.height)}));
        }
    }
    Ok(())
}

pub fn resources(
    out: &Path,
    archive: &[u8],
    exe: &[u8],
    index: &pack::Index,
    items: &mut Vec<Value>,
) -> Result<()> {
    fs::write(
        out.join(ok_tobal2_converter::reaction::FILE),
        ok_tobal2_converter::reaction::extract(exe)?,
    )?;
    if let Some(line) = ok_tobal2_converter::quest::prologue(exe) {
        fs::write(out.join(ok_tobal2_converter::quest::INTRO), line)?;
    }
    let packed = ok_tobal2_converter::play::action_tables(exe)?;
    let tables = ok_tobal2_converter::action::Tables::read(&packed)?;
    fs::write(out.join("parts/actions.bin"), &packed)?;
    fs::write(
        out.join(ok_tobal2_converter::roster::CATALOG_FILE),
        ok_tobal2_converter::roster::catalog(exe)?,
    )?;
    let mut previews = vec![vec![]; index.records.len()];
    for (i, entry) in index.records.iter().enumerate() {
        let b = entry.bytes(archive)?;
        let file = format!("raw/{i:04}.bin");
        fs::write(out.join(&file), b)?;
        let parts = pack::parts(b);
        let mut files = vec![];
        let textures: Vec<_> = if entry.kind == 1 {
            vec![]
        } else {
            texture::scan(b).collect()
        };
        let mut mesh = if entry.kind == 3 {
            crate::mesh::Mesh::arena(&parts, &textures, i)
        } else {
            None
        };
        for (j, part) in parts.iter().enumerate() {
            if part.is_empty() {
                continue;
            }
            let path = format!("parts/{i:04}_{j:03}.bin");
            if entry.kind == 1 && j < 4 {
                let unpacked = rle::decode(part).with_context(|| format!("expanding {i}/{j}"))?;
                fs::write(out.join(&path), &unpacked)?;
                if j == 0 {
                    mesh = crate::mesh::Mesh::fighter(&unpacked);
                }
                if j == 2 {
                    upload_images(out, items, &mut previews[i], &unpacked, i, "skin")?;
                }
            } else {
                fs::write(out.join(&path), part)?;
                if entry.kind == 4 && j == 3 && parts.len() == 4 {
                    upload_images(out, items, &mut previews[i], part, i, "fx")?;
                }
            }
            files.push(path);
            if part.starts_with(b"pBAV")
                && let Some(body) = parts.get(j + 1)
            {
                bank(out, items, part, body, i, j / 2)?;
            }
        }
        if b.starts_with(b"pBAV") {
            // Headers may follow their samples in the index, but precede them on disc.
            let size = pack::dword(b, 12)
                .and_then(|s| s.checked_sub(b.len()))
                .context("invalid VAB size")?;
            let first = entry.sector + entry.size.div_ceil(2048);
            let body = index
                .records
                .iter()
                .find(|r| r.size == size && (first..=first + 1).contains(&r.sector))
                .context("missing sample data")?
                .bytes(archive)?;
            bank(out, items, b, body, i, 0)?;
        }
        let mut offset = 0;
        while b[offset..].starts_with(b"VAGp") {
            let b = &b[offset..];
            ensure!(b.len() >= 48, "short VAG header in {i}");
            let word = |at| u32::from_be_bytes(b[at..at + 4].try_into().unwrap());
            let (n, rate) = (word(12) as usize, word(16));
            ensure!((1000..=96000).contains(&rate), "invalid sample rate in {i}");
            let label = encoding_rs::SHIFT_JIS
                .decode(&b[32..48])
                .0
                .trim_matches(['\0', ' '])
                .to_owned();
            wave(
                out,
                items,
                format!("VAG {i:04}.{offset:05X} / {label}"),
                format!("sfx/voice_{i:04}_{offset:05x}.wav"),
                rate,
                b.get(48..48 + n).context("truncated voice")?,
                i,
            )?;
            offset += 48 + n;
        }
        if entry.kind != 1 {
            previews[i].extend(images(out, items, &textures, i)?);
        }
        let geometry = mesh.map(|m| m.save(out, i)).transpose()?;
        let (category, label) = match entry.kind {
            1 if parts.len() == 6 => ("Models", "Model bundle"),
            2 | 6 => ("Motion", "Motion bundle"),
            3 => ("Arenas", "Arena"),
            4 => ("VFX", "Group 4 bundle"),
            7 => ("Motion", "Action bundle"),
            _ if b.starts_with(b"pQES") => ("Sequences", "SEQ"),
            _ => ("Other", "Resource"),
        };
        let mut item = json!({"type":category,"mesh":geometry,"name":format!("{label} {i:04}"),"detail":format!("Group {} · {} bytes · {} blocks",entry.kind,entry.size,parts.len()),"file":file,"images":previews[i],"parts":files,"id":i,"group":entry.kind,"offset":entry.sector*2048,"bytes":entry.size});
        if matches!(entry.kind, 2 | 6 | 7) {
            let bank = ok_tobal2_converter::motion::Bank::read(
                parts.get(2).context("missing motion data")?,
            )
            .with_context(|| format!("reading motion bank {i}"))?;
            let directory = ok_tobal2_converter::action::Directory::read(
                parts.get(1).context("missing actions")?,
                bank.count(),
            )
            .with_context(|| format!("action directory {i}"))?;
            let mut durations = Vec::with_capacity(bank.count());
            for id in directory.ids() {
                let action = directory
                    .action(id, &tables)
                    .with_context(|| format!("reading action {id} in bank {i}"))?;
                let n = action.clip;
                let clip = bank
                    .clip(n)
                    .with_context(|| format!("validating bank {i} clip {n}"))?;
                durations.push(clip.end_tick);
            }
            item["motion"] = json!({"actions":format!("parts/{i:04}_001.bin"),"first_id":directory.ids().start,"tables":"parts/actions.bin","bank":format!("parts/{i:04}_002.bin"),"end_ticks":durations});
            item["detail"] = json!(format!(
                "{} clips · Group {} · {} bytes",
                bank.count(),
                entry.kind,
                entry.size
            ));
        }
        items.push(item);
    }
    let motions = crate::glb::export(out, archive, exe, index)?;
    for item in items.iter_mut().filter(|item| item["type"] == "Models") {
        if let Some(motion) = item["id"]
            .as_u64()
            .and_then(|id| motions.get(&(id as usize)))
        {
            item["motion"] = motion.clone();
        }
    }
    for &(start, sectors) in &index.gaps {
        let path = format!("raw/gap_{start:05}.bin");
        let b = &archive[start * 2048..((start + sectors) * 2048).min(archive.len())];
        fs::write(out.join(&path), b)?;
        items.push(json!({"type":"Other","name":format!("Unindexed sector {start}"),"file":path,"detail":format!("{sectors} sectors"),"offset":start*2048,"bytes":b.len()}));
    }
    for (i, f) in index.roster.iter().enumerate() {
        let mut unique = vec![];
        for &k in &f.slots {
            if !unique.contains(&k) {
                unique.push(k)
            }
        }
        // Detail levels can reference identical uploads. Keep every file
        // but only offer each distinct image once on a fighter's page.
        let mut images = vec![];
        let mut seen = std::collections::HashSet::new();
        for &k in &unique {
            for path in &previews[k] {
                if seen.insert(fs::read(out.join(path))?) {
                    images.push(path)
                }
            }
        }
        items.push(json!({"type":"Characters","name":f.name,"fighter":i,"models":&f.slots,"detail":format!("No. {i:03} · {} {}",unique.len(),if unique.len()==1{"bundle"}else{"bundles"}),"images":images,"parts":unique.into_iter().map(|k|format!("raw/{k:04}.bin")).collect::<Vec<_>>() }));
    }
    Ok(())
}
