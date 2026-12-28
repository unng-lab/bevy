use bevy_image::Image;

use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};

struct Encoder {
    child: Child,
    next: u32,
    pending: BTreeMap<u32, Vec<u8>>,
}
static ENCODER: OnceLock<Mutex<Encoder>> = OnceLock::new();
pub(super) fn encode(i: u32, image: &Image, fps: u32) {
    let enc = ENCODER.get_or_init(|| {
        let fmt = format!("{:?}", image.texture_descriptor.format);
        assert!(
            fmt.starts_with("Bgra8") || fmt.starts_with("Rgba8"),
            "Unsupported screenshot format {fmt}"
        );
        let pixel = if fmt.starts_with("Bgra") {
            "bgra"
        } else {
            "rgba"
        };
        let mut cmd = Command::new("ffmpeg");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.args([
            "-v",
            "error",
            "-nostdin",
            "-y",
            "-f",
            "rawvideo",
            "-pix_fmt",
            pixel,
            "-s",
            &format!("{}x{}", super::WIDTH, super::HEIGHT),
            "-r",
            &fps.to_string(),
            "-i",
            "pipe:0",
            "-vf",
            "format=yuv420p",
        ]);
        cmd.args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-threads",
            "4",
            "-crf",
            "17",
            "-g",
            &(fps * 2).to_string(),
            "-movflags",
            "+faststart",
        ]);
        let child = cmd
            .arg("recording.mp4")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        Mutex::new(Encoder {
            child,
            next: 0,
            pending: BTreeMap::new(),
        })
    });
    let mut out = enc.lock().unwrap();
    let data = image.data.as_ref().unwrap();
    assert_eq!(data.len(), (super::WIDTH * super::HEIGHT * 4) as usize);
    if i != out.next {
        out.pending.insert(i, data.clone());
        return;
    }
    out.child.stdin.as_mut().unwrap().write_all(data).unwrap();
    out.next += 1;
    loop {
        let key = out.next;
        let Some(buf) = out.pending.remove(&key) else {
            break;
        };
        out.child.stdin.as_mut().unwrap().write_all(&buf).unwrap();
        out.next += 1;
    }
}

pub(super) fn finish(count: u32) {
    let mut out = ENCODER.get().unwrap().lock().unwrap();
    drop(out.child.stdin.take());
    assert!(out.child.wait().unwrap().success());
    assert_eq!(out.next, count);
}
