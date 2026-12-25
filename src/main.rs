mod export;
mod glb;
mod mesh;
mod pack;
use ok_tobal2_converter::rle;
mod streams;
use anyhow::{Context, Result, ensure};
use ok_converter_common::disc::{Disc, Iso};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn locate(path: &Path) -> Result<PathBuf> {
    if path.is_file() {
        return Ok(path.to_owned());
    }
    let mut discs = vec![];
    for entry in fs::read_dir(path)? {
        let p = entry?.path();
        if p.extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
        {
            discs.push(p);
        } else if p.is_dir() && !p.is_symlink() {
            for file in fs::read_dir(p)? {
                let p = file?.path();
                if p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
                {
                    discs.push(p)
                }
            }
        }
    }
    ensure!(
        discs.len() == 1,
        "select one CUE or BIN image explicitly ({} CUE files found)",
        discs.len()
    );
    Ok(discs.remove(0))
}
fn convert(input: &Path, root: &Path, video: bool, only_archive: bool) -> Result<()> {
    let disc = Disc::open_path(&locate(input)?)?;
    let mut iso = Iso::open(disc.data()?)?;
    let mut file = |name: &str| -> Result<Vec<u8>> {
        let (l, n) = iso
            .find(name)
            .with_context(|| format!("missing {name}. Expected Tobal 2 SLPM-86033"))?;
        ensure!(n <= 100_000_000, "invalid size for {name}");
        iso.read_file(l, n)
    };
    let system = file("SYSTEM.CNF")?;
    ensure!(
        String::from_utf8_lossy(&system)
            .to_ascii_uppercase()
            .contains("SLPM_860.33"),
        "not Tobal 2 SLPM-86033"
    );
    let exe = file("SLPM_860.33")?;
    let archive = file("ALLBIN.BIN")?;
    let index = pack::Index::read(&exe, &archive)?;
    ensure!(
        !root.exists() || fs::read_dir(root)?.next().is_none(),
        "output is not empty. Choose a new directory"
    );
    for dir in [
        "raw", "parts", "images", "music", "sfx", "movies", "models", "motions",
    ] {
        fs::create_dir_all(root.join(dir))?
    }
    let mut items = vec![];
    export::resources(root, &archive, &exe, &index, &mut items)?;
    if !only_archive {
        streams::extract(&mut iso, root, video, &mut items)?;
    }
    let mut totals = std::collections::BTreeMap::new();
    for item in &items {
        *totals
            .entry(item["type"].as_str().unwrap())
            .or_insert(0usize) += 1;
    }
    let manifest = json!({"format":1,"disc":"SLPM-86033","counts":totals,"records":index.records.len(),"items":items});
    save_gallery(root, &manifest)?;
    println!(
        "{}\n{}",
        serde_json::to_string_pretty(&totals)?,
        root.join("index.html").display()
    );
    Ok(())
}
fn save_gallery(root: &Path, manifest: &Value) -> Result<()> {
    let data = serde_json::to_string(manifest)?;
    fs::write(root.join("manifest.json"), &data)?;
    fs::write(root.join("catalog.js"), format!("window.TOBAL={data};\n"))?;
    for (name, contents) in [
        ("index.html", include_str!("../gallery/index.html")),
        ("gallery.css", include_str!("../gallery/gallery.css")),
        ("gallery.js", include_str!("../gallery/gallery.js")),
        ("motion.js", include_str!("../gallery/motion.js")),
    ] {
        fs::write(root.join(name), contents)?;
    }
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!(
            "okconv-tobal2 DISC OUTPUT [--raw-movies] [--archive-only]\nokconv-tobal2 --refresh-gallery OUTPUT"
        );
        return Ok(());
    }
    ensure!(args.len() >= 2, "expected an image and an output directory");
    let out = Path::new(&args[1]);
    if args[0] == "--refresh-gallery" {
        let m: Value = serde_json::from_slice(&fs::read(out.join("manifest.json"))?)?;
        ensure!(
            m["format"] == 1 && m["disc"] == "SLPM-86033",
            "not a Tobal 2 export"
        );
        return save_gallery(out, &m);
    }
    ensure!(
        args[2..]
            .iter()
            .all(|s| s == "--raw-movies" || s == "--archive-only"),
        "unknown option"
    );
    convert(
        Path::new(&args[0]),
        out,
        !args.contains(&"--raw-movies".into()),
        args.contains(&"--archive-only".into()),
    )
}
