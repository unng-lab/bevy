//! Snapshot capture in a dedicated child of the host application.
use crate::{choice, json, number, tool, ToolResult, Value};
use bevy_app::AppExit;
use bevy_ecs::prelude::{Commands, MessageWriter, On};
use bevy_math::{vec2, Vec2};
use serde::{Deserialize, Serialize};
mod encoder;

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FPS: u32 = 20;
pub const WIDTH: u32 = 1280;
pub const HEIGHT: u32 = 720;
pub fn rendering() -> bool {
    static RENDERING: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::args_os().skip(1).any(|arg| arg == "--mcp-view"));
    *RENDERING
}
pub const WARM: u32 = 40;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Camera {
    pub at: Vec2,
    pub yaw: i32,
    pub pitch: i32,
    pub distance: i32,
    pub hud: bool,
}

pub fn tools(prefix: &str, targets: &[&str], pos: Value) -> Vec<Value> {
    let flag = json!({"type":"boolean"});
    let mut camera = json!({"x":pos,"z":pos,"id":number(1,i32::MAX as i64),"distance":number(6,600),"pitch":number(10,87),"yaw":number(-360,360),"hud":flag});
    if !targets.is_empty() {
        camera["target"] = choice(targets);
    }
    vec![
        tool(
            &format!("{prefix}_camera"),
            "Set or read 3D camera. Focus with x,z, target, or project id. Angles in degrees, pitch above horizon. Distance in metres. HUD defaults to on.",
            camera,
            &[],
        ),
        tool(
            &format!("{prefix}_frame"),
            "Render the current simulation through Bevy and return a 1280x720 PNG plus its local path. No desktop capture.",
            json!({}),
            &[],
        ),
        tool(
            &format!("{prefix}_record"),
            "Start a silent MP4 (default 20 fps) from the current snapshot. Optional ticks is total simulated time (0 freezes the world), orbit is total yaw change in degrees. The live session does not advance. Poll the matching record_status tool.",
            json!({"fps":number(2,60),"seconds":number(1,120),"ticks":number(0,240000),"orbit":number(-360,360)}),
            &["seconds"],
        ),
        tool(
            &format!("{prefix}_record_status"),
            "Poll the last video, optionally waiting up to 45 seconds. Returns MP4 path and a PNG preview on completion. Cancel stops the active render.",
            json!({"wait_seconds":number(0,45),"cancel":flag}),
            &[],
        ),
    ]
}
fn int(a: &Value, key: &str) -> i32 {
    a[key].as_i64().expect("validated argument") as i32
}
impl Camera {
    pub fn info(self) -> Value {
        json!({"focus":json!({"x":self.at.x,"z":self.at.y}),"distance":self.distance,"yaw":self.yaw,"pitch":self.pitch,"hud":self.hud})
    }
    pub fn change(
        &mut self,
        a: &Value,
        resolve: impl FnOnce() -> Result<(Vec2, i32), String>,
    ) -> Result<(), String> {
        let mut next = *self;
        let has = |k: &str| a.get(k).is_some();
        if has("x") != has("z") || (has("x") as u8 + has("target") as u8 + has("id") as u8) > 1 {
            return Err("Choose one focus: x and z, target, or project id".into());
        }
        if has("x") {
            next.at = vec2(int(a, "x") as f32, int(a, "z") as f32);
        }
        if has("target") || has("id") {
            (next.at, next.distance) = resolve()?;
        }
        if has("distance") {
            next.distance = int(a, "distance");
        }
        if has("yaw") {
            next.yaw = int(a, "yaw");
        }
        if has("pitch") {
            next.pitch = int(a, "pitch");
        }
        if let Some(b) = a["hud"].as_bool() {
            next.hud = b;
        }
        *self = next;
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
pub struct Shot {
    pub camera: Camera,
    pub context: Value,
    fps: u32,
    pub first: u64,
    ticks: u64,
    frames: u32,
    orbit: i32,
}
impl Shot {
    pub fn tick(&self, frame: u32) -> u64 {
        let n = frame.saturating_sub(WARM);
        self.first
            + self.ticks * u64::from(n.min(self.frames - 1)) / u64::from((self.frames - 1).max(1))
    }
    fn info(&self) -> Value {
        json!({"camera":self.camera.info(),"width":WIDTH,"height":HEIGHT,"start_tick":self.first,
          "end_tick":self.first+self.ticks,"frames":self.frames,"orbit":self.orbit,"fps":self.fps,"live_game_advanced":false})
    }

    pub fn yaw(&self, frame: u32) -> f32 {
        let fraction =
            (frame.saturating_sub(WARM) as f32 / (self.frames - 1).max(1) as f32).min(1.);
        (self.camera.yaw as f32 + self.orbit as f32 * fraction).to_radians()
    }
}
pub struct View {
    pub camera: Camera,
    job: Option<JobHandle>,
}

struct JobHandle {
    dir: PathBuf,
    child: Child,
    started: Instant,
    shot: Shot,
}

impl Drop for JobHandle {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(Some(_))) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

impl JobHandle {
    fn spawn(name: &str, snapshot: &str, shot: Shot, args: &[&str]) -> Result<Self, String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(err)?
            .as_nanos();
        let root = std::env::current_dir()
            .map_err(err)?
            .join("previews")
            .join(format!("{name}-mcp"));
        std::fs::create_dir_all(&root).map_err(err)?;
        let dir = root.join(format!("{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).map_err(err)?;
        let log = std::fs::File::create(dir.join("renderer.log")).map_err(err)?;
        let mut cmd = Command::new(std::env::current_exe().map_err(err)?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        cmd.arg("--mcp-view")
            .args(args)
            .env("LOCALAPPDATA", &dir)
            .current_dir(&dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(log);
        let mut job = Self {
            dir,
            child: cmd.spawn().map_err(err)?,
            started: Instant::now(),
            shot,
        };
        let mut pipe = job.child.stdin.take().ok_or("Missing renderer stdin")?;
        writeln!(pipe, "{}", serde_json::to_string(&job.shot).map_err(err)?).map_err(err)?;
        pipe.write_all(snapshot.as_bytes()).map_err(err)?;
        drop(pipe);
        Ok(job)
    }

    fn result(&mut self, wait: u64) -> Result<ToolResult, String> {
        let now = Instant::now();
        let still = self.shot.frames == 1;
        let mut info = self.shot.info();
        loop {
            if let Some(status) = self.child.try_wait().map_err(err)? {
                let png = self.dir.join("frame.png");
                let movie = self.dir.join("recording.mp4");
                if !status.success() || !png.is_file() || (!still && !movie.is_file()) {
                    return Err(format!(
                        "Renderer failed ({status}). See {}",
                        self.dir.join("renderer.log").display()
                    ));
                }
                info["status"] = json!("ready");
                info["elapsed_ms"] = json!(self.started.elapsed().as_millis());
                info["image_path"] = json!(png);
                if !still {
                    info["video_path"] = json!(movie);
                }
                return Ok(ToolResult {
                    data: info,
                    png: Some(std::fs::read(png).map_err(err)?),
                });
            }
            if self.started.elapsed() > Duration::from_secs(if still { 90 } else { 900 }) {
                let _ = self.child.kill();
                return Err("Render timed out".into());
            }
            if now.elapsed() >= Duration::from_secs(wait) {
                info["status"] = json!("recording");
                return Ok(info.into());
            }
            std::thread::sleep(Duration::from_millis(60));
        }
    }
}

impl View {
    pub fn new(camera: Camera) -> Self {
        Self { camera, job: None }
    }
    pub fn status(&mut self, a: &Value) -> Result<ToolResult, String> {
        let job = self.job.as_mut().ok_or("No recording in this session")?;
        if a["cancel"] == true && job.child.try_wait().map_err(err)?.is_none() {
            self.job = None;
            return Ok(json!({"status":"cancelled"}).into());
        }
        job.result(a["wait_seconds"].as_u64().unwrap_or(0))
    }
    pub fn render(
        &mut self,
        prefix: &str,
        still: bool,
        a: &Value,
        first: u64,
        context: Value,
        args: &[&str],
        snapshot: impl FnOnce() -> Result<String, String>,
    ) -> Result<ToolResult, String> {
        if prefix.is_empty()
            || !prefix
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return Err("Invalid capture prefix".into());
        }
        let fps = a["fps"].as_u64().unwrap_or(FPS.into()) as u32;
        if let Some(j) = &mut self.job
            && j.child.try_wait().map_err(err)?.is_none()
        {
            return Err("A recording is running. Poll record_status first.".into());
        }

        let frames = if still {
            1
        } else {
            int(a, "seconds") as u32 * fps
        };
        let ticks = a["ticks"].as_u64().unwrap_or(u64::from(frames - 1));
        first.checked_add(ticks).ok_or("Capture tick overflow")?;
        let shot = Shot {
            camera: self.camera,
            context,
            fps,
            first,
            frames,
            ticks,
            orbit: a["orbit"].as_i64().unwrap_or(0) as i32,
        };
        let mut job = JobHandle::spawn(prefix, &snapshot()?, shot, args)?;
        if still {
            return job.result(91);
        }
        let result = job.result(0);
        self.job = Some(job);
        result
    }
}
pub fn shot() -> &'static Shot {
    SHOT.get().expect("renderer settings")
}
// Only the hidden child owns this singleton. The parent stays headless.
static SHOT: OnceLock<Shot> = OnceLock::new();
pub fn load() -> String {
    let mut packet = String::new();
    std::io::stdin()
        .read_to_string(&mut packet)
        .expect("renderer input");
    let (header, snapshot) = packet.split_once('\n').expect("capture header");
    let shot: Shot = serde_json::from_str(header).expect("capture settings");
    assert!((1..=7200).contains(&shot.frames));
    assert!((2..=60).contains(&shot.fps));
    assert!(SHOT.set(shot).is_ok());
    snapshot.to_owned()
}

pub fn hide_hud() -> bool {
    SHOT.get().is_some_and(|s| !s.camera.hud)
}

pub fn capture(c: &mut Commands, i: u32, exit: &mut MessageWriter<AppExit>) {
    use bevy_render::view::screenshot::{Screenshot, ScreenshotCaptured};
    use std::sync::atomic::{AtomicU32, Ordering};
    static WRITTEN: AtomicU32 = AtomicU32::new(0);
    let shot = SHOT.get().expect("renderer settings");
    if (WARM..WARM + shot.frames).contains(&i) {
        let n = i - WARM;
        c.spawn(Screenshot::primary_window())
            .observe(move |event: On<ScreenshotCaptured>| {
                if n == shot.frames / 2 {
                    event
                        .image
                        .clone()
                        .try_into_dynamic()
                        .expect("convert frame")
                        .into_rgb8()
                        .save("frame.png")
                        .expect("save PNG");
                }
                if shot.frames > 1 {
                    encoder::encode(n, &event.image, shot.fps);
                }
                WRITTEN.fetch_add(1, Ordering::Release);
            });
    }
    // ScreenshotCaptured runs asynchronously. Wait for actual readbacks, not an
    // assumed count of spare frames while shaders are still compiling.
    if i >= WARM + shot.frames && WRITTEN.load(Ordering::Acquire) == shot.frames {
        if shot.frames > 1 {
            encoder::finish(shot.frames);
        }
        assert!(std::path::Path::new("frame.png").is_file());
        exit.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn camera() -> Camera {
        Camera {
            at: Vec2::ZERO,
            yaw: 10,
            pitch: 45,
            distance: 10,
            hud: false,
        }
    }
    #[test]
    fn orbit_and_tick_interpolation_clamp_before_and_after_capture() {
        let shot = Shot {
            camera: camera(),
            first: 900,
            ticks: 70,
            frames: 4,
            orbit: -90,
            fps: 20,
            context: Value::Null,
        };
        assert_eq!(shot.tick(0), 900);
        assert_eq!(shot.tick(WARM + 1), 923);
        assert_eq!(shot.tick(WARM + 3), 970);
        assert_eq!(shot.tick(WARM + 20), 970);
        assert_eq!(shot.yaw(WARM + 3), (-80f32).to_radians());
        let still = Shot {
            frames: 1,
            ticks: 0,
            orbit: 0,
            ..shot
        };
        assert_eq!(still.tick(WARM + 1), 900);
    }

    #[test]
    fn invalid_focus_never_partially_applies() {
        let mut c = camera();
        assert!(c
            .change(&json!({"x":1,"yaw":50}), || unreachable!())
            .is_err());
        assert!(c
            .change(&json!({"x":1,"z":2,"id":4}), || unreachable!())
            .is_err());
        assert!(c
            .change(&json!({"id":4,"yaw":50}), || Err("expired".into()))
            .is_err());
        assert_eq!(c.yaw, 10);
        c.change(&json!({"target":"origin","distance":32}), || {
            Ok((Vec2::ONE, 14))
        })
        .unwrap();
        assert_eq!(c.distance, 32);
        assert_eq!(c.at, Vec2::ONE);
    }
}
