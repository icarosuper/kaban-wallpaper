//! What playback costs: measured in the processes that are running and estimated for any wallpaper and effects.

use crate::color::Filter;
use crate::control::Running;
use crate::effect::Effects;
use crate::format::{Cell, Reader};
use crate::render::Renderer;
use anyhow::{Context, Result, ensure};
use rustix::time::{ClockId, clock_gettime};
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

/// Excerpts of the video that the estimate goes through, so that it does not depend on a single scene.
const EXCERPTS: u32 = 6;
/// Frames drawn before measuring each excerpt: both buffers have to leave the previous one.
const WARM_UP: u32 = 2;
/// Memory of a playback process besides the screen buffers, in MB, and what `bloom` adds per cell, in bytes
/// (see `docs/optimization.md`).
const BASE_MEMORY: f64 = 9.0;
const BLOOM_MEMORY: usize = 20;

/// CPU time used by this thread, in seconds.
fn cpu_time() -> f64 {
    let t = clock_gettime(ClockId::ThreadCPUTime);
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

fn round(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// CPU, in % of one core, and memory of the running processes, over `seconds`.
/// Without a process (it ended meanwhile), the result has nothing for it.
pub fn measure(running: &[Running], seconds: f64) -> Vec<Option<(f64, f64)>> {
    let cpu = |pid: i32| -> Option<f64> {
        let text = std::fs::read_to_string(format!("/proc/{pid}/schedstat")).ok()?;
        text.split(' ').next()?.parse().ok()
    };
    let memory = |pid: i32| -> Option<f64> {
        let text = std::fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).ok()?;
        let line = text.lines().find_map(|l| l.strip_prefix("Pss:"))?;
        Some(line.trim().trim_end_matches(" kB").parse::<f64>().ok()? / 1024.0)
    };
    let start = Instant::now();
    let before: Vec<_> = running.iter().map(|r| cpu(r.pid)).collect();
    std::thread::sleep(Duration::from_secs_f64(seconds));
    let elapsed = start.elapsed().as_nanos() as f64;
    let result = |(r, before): (&Running, Option<f64>)| Some((round((cpu(r.pid)? - before?) / elapsed * 100.0), round(memory(r.pid)?)));
    running.iter().zip(before).map(result).collect()
}

/// A playback without a screen: the same drawing, over the same two buffers.
struct Playback {
    renderer: Renderer,
    bloom: Option<crate::bloom::Bloom>,
    buffers: [(Vec<u32>, crate::render::Drawn); 2],
    time: f64,
}

impl Playback {
    fn draw(&mut self, cells: &[Cell], turn: usize) -> f64 {
        let start = cpu_time();
        if let Some(bloom) = &mut self.bloom {
            bloom.update(cells);
        }
        let glow = self.bloom.as_ref().map_or(&[][..], |b| b.glow());
        let (_, shown) = &self.buffers[1 - turn];
        self.renderer.damage(shown, cells, glow, |r| {
            std::hint::black_box(r);
        });
        let (px, drawn) = &mut self.buffers[turn];
        self.renderer.update(px, drawn, cells, glow);
        cpu_time() - start
    }
}

/// Estimates the CPU, in % of one core, of a wallpaper on a screen of this size, and what each effect adds.
///
/// It draws excerpts of the video in memory, at the pace of playback: in a hurry, the processor would run at a higher clock
/// and with everything in the cache. Every version draws the same frames, so the difference between them is the effect.
pub fn estimate(wallpaper: &Path, (w, h): (usize, usize), effects: Effects, seconds: f64) -> Result<Value> {
    let mut reader = Reader::open(wallpaper)?;
    let header = reader.header.clone();
    let parts = effects.parts();
    let filter = Filter::new(effects, wallpaper)?;
    let mut versions = Vec::new();
    for n in 0..=parts.len() {
        let renderer = Renderer::new(&header, w, h, &filter.with(Effects::new(&parts[..n])))?;
        let buffer = || {
            let mut px = vec![0; w * h];
            renderer.clear(&mut px);
            (px, renderer.undrawn())
        };
        versions.push(Playback {
            buffers: [buffer(), buffer()],
            bloom: renderer.bloom(),
            renderer,
            time: 0.0,
        });
    }
    let fps = header.fps_milli as f64 / 1000.0;
    let period = Duration::from_secs_f64(1.0 / fps);
    let excerpts = EXCERPTS.min(header.frames.div_ceil(4));
    let frames = ((seconds * fps / excerpts as f64) as u32).clamp(1, (header.frames / excerpts).saturating_sub(WARM_UP).max(1));
    let mut cells = vec![Cell::default(); header.cells()];
    let (mut read, mut measured, mut turn, mut at) = (0.0, 0, 0, 0);
    for excerpt in 0..excerpts {
        while at < excerpt * (header.frames / excerpts) {
            reader.next_frame(&mut cells)?;
            at += 1;
        }
        let mut due = Instant::now();
        for i in 0..frames + WARM_UP {
            let start = cpu_time();
            reader.next_frame(&mut cells)?;
            let reading = cpu_time() - start;
            at += 1;
            // The order rotates, so no version always gets the cache as another one left it.
            let n = versions.len();
            for v in 0..n {
                let version = &mut versions[(v + i as usize) % n];
                let time = version.draw(&cells, turn);
                if i >= WARM_UP {
                    version.time += time;
                }
            }
            if i >= WARM_UP {
                read += reading;
                measured += 1;
            }
            turn = 1 - turn;
            due += period;
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
    }
    let animated = header.frames > 1;
    let percent = |time: f64| if animated { time / measured as f64 * fps * 100.0 } else { 0.0 };
    let base = percent(read + versions[0].time);
    let added: Vec<_> = parts
        .iter()
        .zip(versions.windows(2))
        .map(|(part, v)| json!({"effect": part.to_string(), "adds_cpu_percent": round(percent(v[1].time - v[0].time))}))
        .collect();
    // Of the two buffers, half counts for the compositor, which also maps them.
    let bloom = effects.bloom().map_or(0, |_| header.cells() * BLOOM_MEMORY);
    let last = versions.last().context("no version to measure")?;
    Ok(json!({
        "size": format!("{w}x{h}"),
        "cpu_percent": round(percent(read + last.time)),
        "memory_mb": round((w * h * 4 + bloom) as f64 / 1024.0 / 1024.0 + BASE_MEMORY),
        "without_effects_cpu_percent": round(base),
        "effects": added,
    }))
}

/// Version for people.
pub fn text(v: &Value) -> String {
    if let Some(list) = v.as_array() {
        return list.iter().map(text).collect::<Vec<_>>().join("\n\n");
    }
    let cost = |v: &Value| {
        format!(
            "{:.1}% of one CPU core, {:.0} MB of RAM",
            number(&v["cpu_percent"]),
            number(&v["memory_mb"])
        )
    };
    let estimate = &v["estimate"];
    let name = v["name"].as_str().unwrap_or_default();
    let mut lines = Vec::new();
    if let Some(output) = v["output"].as_str() {
        let off = if v["connected"] == json!(false) {
            " (monitor off or disconnected)"
        } else {
            ""
        };
        lines.push(format!("{name} on {output}: {}{off}", cost(v)));
    }
    if let Some(size) = estimate["size"].as_str() {
        let title = if lines.is_empty() {
            format!("{name}, estimate")
        } else {
            "  estimate".into()
        };
        lines.push(format!("{title} at {size}: {}", cost(estimate)));
        lines.push(format!(
            "    {:<14}{:>6.1}%",
            "no effects",
            number(&estimate["without_effects_cpu_percent"])
        ));
        for e in estimate["effects"].as_array().into_iter().flatten() {
            let effect = format!("+ {}", e["effect"].as_str().unwrap_or_default());
            lines.push(format!("    {effect:<14}{:>6.1}%", number(&e["adds_cpu_percent"]).max(0.0)));
        }
    }
    lines.join("\n")
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}

pub fn check_seconds(seconds: f64) -> Result<()> {
    ensure!((0.5..=60.0).contains(&seconds), "--seconds goes from 0.5 to 60");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_shows_what_each_effect_adds() {
        let estimate = json!({"size": "8x6", "cpu_percent": 3.0, "memory_mb": 9.0, "without_effects_cpu_percent": 1.0,
            "effects": [{"effect": "curve=40", "adds_cpu_percent": 2.0}]});
        let v = json!({"name": "a", "estimate": estimate});
        let expected = "a, estimate at 8x6: 3.0% of one CPU core, 9 MB of RAM\n    no effects       1.0%\n    + curve=40       2.0%";
        assert_eq!(text(&v), expected);
        let running = json!([{"output": "DP-1", "name": "a", "cpu_percent": 3.2, "memory_mb": 17.0}]);
        assert_eq!(text(&running), "a on DP-1: 3.2% of one CPU core, 17 MB of RAM");
    }
}
