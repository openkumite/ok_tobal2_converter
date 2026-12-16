use anyhow::{Context, Result, ensure};
use ok_converter_common::{disc::Iso, psx};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

fn read(iso: &mut Iso, lba: u32, size: u32) -> Result<Vec<u8>> {
    let n = u64::from(size).div_ceil(2048);
    ensure!(n <= 50000, "invalid stream size");
    let data = iso.raw(lba.into(), n)?;
    ensure!(
        data.len() as u64 == n * 2352,
        "short stream read at LBA {lba}"
    );
    Ok(data)
}
pub fn extract(iso: &mut Iso, out: &Path, video: bool, items: &mut Vec<Value>) -> Result<()> {
    for (index, (name, lba, bytes)) in iso.files.clone().into_iter().enumerate() {
        let movie = name.ends_with(".STR");
        if !movie && !name.ends_with(".XA") {
            continue;
        }
        let data = read(iso, lba, bytes)?;
        eprintln!("Reading {name}");
        if movie {
            let mut frames = 0;
            let mut end = 0;
            for (i, b) in data.as_chunks::<2352>().0.iter().enumerate() {
                if b[24..30] == [0x60, 1, 1, 0x80, 0, 0] {
                    frames += 1;
                    end = i + 1
                }
            }
            ensure!(frames > 0, "missing video frames in {name}");
            let fps = if frames * 150 > end * 22 { 30 } else { 15 };
            let file = if video {
                let file = format!("movies/{index:02}.mp4");
                transcode(&data, &out.join(&file), fps)
                    .with_context(|| format!("decoding {name}"))?;
                file
            } else {
                let file = format!("movies/{index:02}.str");
                fs::write(out.join(&file), data)?;
                file
            };
            items.push(json!({"type":"Movies","name":name,"file":file,"detail":format!("{fps} fps · {frames} frames"),"lba":lba,"bytes":bytes}));
        } else {
            let mut channels: BTreeMap<(u8, u8), Vec<Vec<u8>>> = BTreeMap::new();
            for sector in data.as_chunks::<2352>().0.iter().filter(|s| s[18] & 4 != 0) {
                channels
                    .entry((sector[16], sector[17]))
                    .or_default()
                    .push(sector.to_vec());
            }
            ensure!(
                !channels.is_empty(),
                "no XA channels in {name}. Use the raw Mode 2 disc, including audio sectors"
            );
            for ((id, ch), sectors) in channels {
                let pcm = psx::decode_xa(&sectors)?;
                let file = format!("music/{index:02}_{id}_{ch}.flac");
                fs::write(out.join(&file), psx::flac(&pcm)?)?;
                let seconds = pcm.samples.len() / (usize::from(pcm.channels) * pcm.rate as usize);
                items.push(json!({"type":"Music","name":format!("{name} / CH {ch:02}"),"file":file,"lba":lba,"detail":format!("{}:{:02} · {} Hz · {} channels",seconds/60,seconds%60,pcm.rate,pcm.channels)}));
            }
        }
    }
    Ok(())
}
fn transcode(data: &[u8], out: &Path, fps: usize) -> Result<()> {
    let mut child = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "psxstr",
            "-r",
            &fps.to_string(),
            "-i",
            "pipe:0",
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-c:v",
            "libx264",
            "-threads",
            "4",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-crf",
            "18",
            "-c:a",
            "aac",
            "-movflags",
            "+faststart",
        ])
        .arg(out)
        .stdin(Stdio::piped())
        .spawn()
        .context("install FFmpeg or use --raw-movies")?;
    let written = child
        .stdin
        .take()
        .context("FFmpeg input unavailable")?
        .write_all(data);
    let status = child.wait()?;
    ensure!(status.success(), "FFmpeg failed ({status})");
    written?;
    Ok(())
}
