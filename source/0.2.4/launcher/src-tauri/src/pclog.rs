//! Whiskey's PC log: while the game runs (Play or a benchmark), the whole
//! computer is measured every two seconds: processor, graphics card, memory,
//! disks, network, other programs and the game's own frame rate. The numbers
//! go to `logs/pc-<date>.csv` beside Whiskey, a plain summary to the `.txt`
//! with the same name, and both to the Logs page. It only reads.
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};

use serde::Serialize;

#[cfg(windows)]
mod sampler;

/// Seconds between two measurements.
pub(crate) const EVERY: u64 = 2;
/// A stutter for the summary: a single picture that took longer than this.
const LONG_MS: f32 = 100.0;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Gpu {
    pub load: f32,
    pub used_gb: f32,
    pub total_gb: f32,
    pub temperature: f32,
    pub clock: f32,
    pub memory_clock: f32,
    pub watts: f32,
    pub watts_limit: f32,
    pub fan: f32,
    /// NVML's reasons for a lower clock.
    pub slowed: u64,
    pub encoder: f32,
    pub decoder: f32,
}

/// The card slowed itself down: heat (software, hardware) and power.
const HEAT: u64 = 0x20 | 0x40;
const POWER: u64 = 0x04 | 0x80;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Disk {
    pub name: String,
    pub busy: f32,
    pub read_mb: f32,
    pub write_mb: f32,
    pub read_ms: f32,
    pub write_ms: f32,
}

/// One measurement. Processor shares are of the whole processor.
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Sample {
    pub at: f32,
    pub cpu: f32,
    pub busiest_thread: f32,
    pub interrupts: f32,
    pub speed: Option<f32>,
    pub game: f32,
    pub programs: Vec<(String, f32)>,
    pub ram_free_gb: f32,
    pub ram_total_gb: f32,
    pub commit_gb: f32,
    pub commit_limit_gb: f32,
    pub game_ram_gb: f32,
    pub game_threads: u32,
    pub hard_faults: f32,
    pub game_read_mb: f32,
    pub game_write_mb: f32,
    pub disks: Vec<Disk>,
    pub network_mb: f32,
    pub gpu: Option<Gpu>,
    /// Other programs on the graphics card, from the last ten seconds.
    pub gpu_programs: Vec<(String, f32)>,
    pub fps: Option<f32>,
    pub longest_ms: Option<f32>,
}

impl Sample {
    fn others(&self) -> f32 {
        (self.cpu - self.game).max(0.0)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Stutter {
    at: f32,
    ms: f32,
}

/// What the game's own log says about its pictures.
#[derive(Debug, Default)]
struct Frames {
    fps: Option<f32>,
    longest: Option<f32>,
    rates: Vec<f32>,
    stutters: Vec<Stutter>,
}

/// The number right before `end`, or right after `start`.
fn number_before(line: &str, end: &str) -> Option<f32> {
    let head = &line[..line.find(end)?];
    let from = head.rfind(|c: char| !(c.is_ascii_digit() || c == '.')).map_or(0, |i| i + 1);
    head[from..].parse().ok()
}

fn number_after(line: &str, start: &str) -> Option<f32> {
    let tail = &line[line.find(start)? + start.len()..];
    let to = tail.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(tail.len());
    tail[..to].parse().ok()
}

impl Frames {
    fn line(&mut self, line: &str, at: f32) {
        if line.contains(" ms/frame")
            && let Some(fps) = number_before(line, " fps, ")
        {
            // Menus and loading screens draw next to nothing and run at hundreds.
            let drawing = number_before(line, " draws/frame").is_some_and(|draws| draws >= 500.0);
            self.fps = Some(fps);
            if drawing && fps < 400.0 {
                self.rates.push(fps);
            }
        } else if line.contains("hitch: frame interval exceeded threshold")
            && let Some(ms) = number_after(line, "dt_ms=")
        {
            self.longest = Some(self.longest.unwrap_or(0.0).max(ms));
            // Nothing before the first drawn world counts: that is loading.
            if ms >= LONG_MS && !self.rates.is_empty() {
                self.stutters.push(Stutter { at, ms });
            }
        }
    }
}

/// Follows a log another program is still writing.
struct Tail {
    path: PathBuf,
    from: u64,
    rest: Vec<u8>,
}

impl Tail {
    fn new(path: PathBuf, from: u64) -> Self {
        Self { path, from, rest: Vec::new() }
    }

    fn read(&mut self, mut line: impl FnMut(&str)) {
        let Ok(mut file) = fs::File::open(&self.path) else { return };
        let len = file.metadata().map_or(0, |meta| meta.len());
        if len < self.from {
            // The log began again.
            self.from = 0;
            self.rest.clear();
        }
        let mut new = Vec::new();
        if file.seek(SeekFrom::Start(self.from)).is_err() || file.take(8 << 20).read_to_end(&mut new).is_err() {
            return;
        }
        self.from += new.len() as u64;
        self.rest.extend_from_slice(&new);
        while let Some(end) = self.rest.iter().position(|byte| *byte == b'\n') {
            let whole: Vec<u8> = self.rest.drain(..=end).collect();
            line(&String::from_utf8_lossy(&whole));
        }
        if self.rest.len() > 1 << 20 {
            self.rest.clear();
        }
    }
}

const HEADER: &str = "seconds,fps,longest_ms,cpu,busiest_thread,interrupts,cpu_speed,game_cpu,other_cpu,programs,\
ram_free_gb,commit_gb,commit_limit_gb,game_ram_gb,game_threads,hard_faults_s,game_read_mb_s,game_write_mb_s,\
gpu,vram_gb,gpu_c,gpu_mhz,vram_mhz,gpu_w,gpu_fan,gpu_slowed,gpu_encoder,gpu_decoder,gpu_programs,disks,network_mb_s";

fn list(items: &[(String, f32)]) -> String {
    items.iter().map(|(name, value)| format!("{}:{value:.1}", name.replace([',', '|', ':'], " "))).collect::<Vec<_>>().join("|")
}

fn row(s: &Sample) -> String {
    let some = |value: Option<f32>| value.map_or(String::new(), |v| format!("{v:.1}"));
    let gpu = s.gpu.as_ref().map_or_else(
        || ",".repeat(9),
        |g| {
            format!(
                "{:.0},{:.2},{:.0},{:.0},{:.0},{:.0},{:.0},{:#x},{:.0},{:.0}",
                g.load, g.used_gb, g.temperature, g.clock, g.memory_clock, g.watts, g.fan, g.slowed, g.encoder, g.decoder
            )
        },
    );
    let disks = s
        .disks
        .iter()
        .map(|d| {
            format!(
                "{}={:.0}%/{:.1}r/{:.1}w/{:.1}ms/{:.1}ms",
                d.name.replace([',', '|'], " "), d.busy, d.read_mb, d.write_mb, d.read_ms, d.write_ms
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    format!(
        "{:.0},{},{},{:.1},{:.1},{:.1},{},{:.1},{:.1},{},{:.2},{:.2},{:.2},{:.2},{},{:.0},{:.1},{:.1},{gpu},{},{disks},{:.2}",
        s.at, some(s.fps), some(s.longest_ms), s.cpu, s.busiest_thread, s.interrupts, some(s.speed), s.game, s.others(),
        list(&s.programs), s.ram_free_gb, s.commit_gb, s.commit_limit_gb, s.game_ram_gb, s.game_threads, s.hard_faults,
        s.game_read_mb, s.game_write_mb, list(&s.gpu_programs), s.network_mb
    )
}

fn mean(values: impl Iterator<Item = f32>) -> f32 {
    let (sum, count) = values.fold((0.0, 0u32), |(sum, count), value| (sum + value, count + 1));
    if count == 0 { 0.0 } else { sum / count as f32 }
}

fn largest(values: impl Iterator<Item = f32>) -> f32 {
    values.fold(0.0, f32::max)
}

fn smallest(values: impl Iterator<Item = f32>) -> f32 {
    values.fold(f32::INFINITY, f32::min)
}

fn clock(seconds: f32) -> String {
    format!("{}:{:02}", seconds as u32 / 60, seconds as u32 % 60)
}

/// The largest of a list of programs over the whole recording.
fn ranked<'a>(lists: impl Iterator<Item = &'a Vec<(String, f32)>>, count: usize) -> Vec<(String, f32)> {
    let mut sums: BTreeMap<&str, f32> = BTreeMap::new();
    for (name, value) in lists.flatten() {
        *sums.entry(name).or_default() += value;
    }
    let mut all: Vec<_> = sums.into_iter().map(|(name, sum)| (name.to_owned(), sum / count.max(1) as f32)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all
}

fn names(items: &[(String, f32)], at_least: f32, most: usize) -> String {
    items
        .iter()
        .filter(|(_, share)| *share >= at_least)
        .take(most)
        .map(|(name, share)| format!("{name} {share:.0}%"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// What was unusual on the PC around one moment.
fn unusual(samples: &[Sample], at: f32) -> Vec<String> {
    let near: Vec<_> = samples.iter().filter(|s| (s.at - at).abs() <= EVERY as f32 + 0.5).collect();
    let mut found = Vec::new();
    if near.is_empty() {
        return found;
    }
    let usual = mean(samples.iter().map(Sample::others));
    let others = largest(near.iter().map(|s| s.others()));
    if others > usual + 12.0 {
        let who = ranked(near.iter().map(|s| &s.programs), near.len());
        found.push(format!("other programs jumped to {others:.0}% of the processor ({})", names(&who, 1.0, 2)));
    }
    for disk in near.iter().flat_map(|s| &s.disks) {
        if (disk.busy >= 80.0 || disk.read_ms >= 40.0) && !found.iter().any(|f| f.contains(&disk.name)) {
            found.push(format!(
                "{} was {:.0}% busy (reading {:.0} and writing {:.1} MB a second; a read took {:.0} ms, a write {:.0} ms)",
                disk.name, disk.busy, disk.read_mb, disk.write_mb, disk.read_ms, disk.write_ms
            ));
        }
    }
    let read = largest(near.iter().map(|s| s.game_read_mb));
    if read > 60.0 && read > 3.0 * mean(samples.iter().map(|s| s.game_read_mb)) {
        found.push(format!("the game was loading {read:.0} MB a second"));
    }
    if near.iter().filter_map(|s| s.gpu.as_ref()).any(|g| g.total_gb > 0.0 && g.used_gb > g.total_gb * 0.96) {
        found.push("the graphics card's memory was full".to_owned());
    }
    if smallest(near.iter().map(|s| s.ram_free_gb)) < 1.0 {
        found.push("the PC had almost no free memory".to_owned());
    }
    if largest(near.iter().map(|s| s.hard_faults)) > 400.0 {
        found.push("Windows was fetching the game's memory back from the disk".to_owned());
    }
    if near.iter().filter_map(|s| s.gpu.as_ref()).any(|g| g.slowed & HEAT != 0) {
        found.push("the graphics card was slowing down because of heat".to_owned());
    }
    if found.is_empty() && largest(near.iter().map(|s| s.cpu)) >= 95.0 {
        found.push("the processor was completely full".to_owned());
    }
    found
}

/// The recording in plain words, one line each. `drives`: name, free GB.
fn summary(processor: &str, card: &str, drives: &[(String, f32)], samples: &[Sample], frames: &Frames) -> Vec<String> {
    let Some(last) = samples.last() else { return vec!["Nothing was recorded yet.".to_owned()] };
    // From the first drawn world on, when the game said so; loading is another matter.
    let n = samples.len();
    let minutes = last.at / 60.0;
    let mut lines = vec![format!("Recorded {minutes:.0} minutes, one measurement every {EVERY} seconds.")];
    if !frames.rates.is_empty() {
        let mean_fps = frames.rates.len() as f32 / frames.rates.iter().map(|r| 1.0 / r.max(0.1)).sum::<f32>();
        let longest = largest(frames.stutters.iter().map(|s| s.ms));
        let played = frames.rates.len() as f32 * 5.0 / 60.0;
        lines.push(format!(
            "Game: {mean_fps:.1} fps on average, {:.1} in the slowest 5 seconds. {}",
            smallest(frames.rates.iter().copied()),
            if frames.stutters.is_empty() {
                format!("No picture took longer than {LONG_MS:.0} ms.")
            } else {
                format!(
                    "{} stutters longer than {LONG_MS:.0} ms ({:.1} a minute), the longest {longest:.0} ms.",
                    frames.stutters.len(),
                    frames.stutters.len() as f32 / played.max(0.1)
                )
            }
        ));
    }
    let who = ranked(samples.iter().map(|s| &s.programs), n);
    let others = mean(samples.iter().map(Sample::others));
    let busy = names(&who, 0.5, 5);
    let speeds: Vec<f32> = samples.iter().filter_map(|s| s.speed).collect();
    lines.push(format!(
        "Processor ({processor}): {:.0}% busy. The game used {:.0}%, everything else {others:.0}%{}.{}",
        mean(samples.iter().map(|s| s.cpu)),
        mean(samples.iter().map(|s| s.game)),
        if busy.is_empty() { String::new() } else { format!(" ({busy})") },
        if speeds.is_empty() { String::new() } else { format!(" It ran at {:.0}% of its normal speed.", mean(speeds.iter().copied())) }
    ));
    let cards: Vec<&Gpu> = samples.iter().filter_map(|s| s.gpu.as_ref()).collect();
    let share = |mask: u64| cards.iter().filter(|g| g.slowed & mask != 0).count() as f32 * 100.0 / cards.len().max(1) as f32;
    if cards.is_empty() {
        lines.push(format!("Graphics card ({card}): it could not be read. Only NVIDIA cards can be."));
    } else {
        let on_card = names(&ranked(samples.iter().map(|s| &s.gpu_programs), n), 1.0, 3);
        lines.push(format!(
            "Graphics card ({card}): {:.0}% busy, up to {:.0} °C and {:.0} of {:.0} W. Its memory: {:.1} of {:.1} GB used at most.{}",
            mean(cards.iter().map(|g| g.load)),
            largest(cards.iter().map(|g| g.temperature)),
            largest(cards.iter().map(|g| g.watts)),
            largest(cards.iter().map(|g| g.watts_limit)),
            largest(cards.iter().map(|g| g.used_gb)),
            largest(cards.iter().map(|g| g.total_gb)),
            if on_card.is_empty() { String::new() } else { format!(" Other programs on it: {on_card}.") }
        ));
    }
    let free = smallest(samples.iter().map(|s| s.ram_free_gb));
    lines.push(format!(
        "Memory: at least {free:.1} of {:.0} GB stayed free. The game used up to {:.1} GB.",
        last.ram_total_gb,
        largest(samples.iter().map(|s| s.game_ram_gb))
    ));
    let mut disks: BTreeMap<&str, Vec<&Disk>> = BTreeMap::new();
    for disk in samples.iter().flat_map(|s| &s.disks) {
        disks.entry(&disk.name).or_default().push(disk);
    }
    if !disks.is_empty() {
        let each: Vec<_> = disks
            .iter()
            .map(|(name, all)| {
                format!(
                    "{name} {:.0}% busy (at most {:.0}%), slowest read {:.0} ms",
                    mean(all.iter().map(|d| d.busy)),
                    largest(all.iter().map(|d| d.busy)),
                    largest(all.iter().map(|d| d.read_ms))
                )
            })
            .collect();
        lines.push(format!("Disks: {}.", each.join("; ")));
    }
    if !drives.is_empty() {
        let each: Vec<_> = drives.iter().map(|(name, free)| format!("{name} {free:.0} GB")).collect();
        lines.push(format!("Free space: {}.", each.join(", ")));
    }

    let (mut by_cpu, mut by_card, mut by_disk) = (0, 0, 0);
    for s in samples {
        let card = s.gpu.as_ref().map_or(0.0, |g| g.load);
        if card >= 95.0 {
            by_card += 1;
        } else if s.cpu >= 90.0 || (s.busiest_thread >= 97.0 && card < 90.0) {
            by_cpu += 1;
        } else if s.disks.iter().any(|d| d.busy >= 90.0) {
            by_disk += 1;
        }
    }
    let part = |count: i32| count as f32 * 100.0 / n as f32;
    let mut held: Vec<_> = [("the processor", part(by_cpu)), ("the graphics card", part(by_card)), ("a disk", part(by_disk))]
        .into_iter()
        .filter(|(_, share)| *share >= 5.0)
        .collect();
    held.sort_by(|a, b| b.1.total_cmp(&a.1));
    lines.push(if held.is_empty() {
        "What held the game back: nothing on the PC was full for long.".to_owned()
    } else {
        format!(
            "What held the game back: {}.",
            held.iter().map(|(what, share)| format!("{what} ({share:.0}% of the time)")).collect::<Vec<_>>().join(", ")
        )
    });

    let mut look = Vec::new();
    if let Some(total) = cards.first().map(|g| g.total_gb)
        && largest(cards.iter().map(|g| g.used_gb)) > total * 0.96
    {
        look.push("the graphics card's memory was full at times".to_owned());
    }
    if share(HEAT) >= 2.0 {
        look.push(format!("the graphics card slowed down because of heat {:.0}% of the time", share(HEAT)));
    }
    if share(POWER) >= 25.0 {
        look.push(format!("the graphics card was at its power limit {:.0}% of the time", share(POWER)));
    }
    if free < 1.5 {
        look.push("the PC nearly ran out of memory".to_owned());
    }
    if last.commit_limit_gb > 0.0 && largest(samples.iter().map(|s| s.commit_gb)) > last.commit_limit_gb * 0.93 {
        look.push("Windows nearly ran out of virtual memory (page file)".to_owned());
    }
    if !speeds.is_empty() && mean(speeds.iter().copied()) < 90.0 {
        look.push("the processor ran below its normal speed (heat or a power plan)".to_owned());
    }
    if let Some((_, share)) = who.iter().find(|(name, _)| name.eq_ignore_ascii_case("MsMpEng"))
        && *share >= 1.5
    {
        look.push(format!("the virus scanner (MsMpEng) used {share:.0}% of the processor"));
    }
    if mean(samples.iter().map(|s| s.interrupts)) >= 4.0 {
        look.push("a driver keeps the processor busy (interrupts)".to_owned());
    }
    for (name, free) in drives.iter().filter(|(_, free)| *free < 15.0) {
        look.push(format!("{name} has only {free:.0} GB free"));
    }
    if !look.is_empty() {
        lines.push(format!("Worth a look: {}.", look.join("; ")));
    }

    let mut worst = frames.stutters.clone();
    worst.sort_by(|a, b| b.ms.total_cmp(&a.ms));
    worst.truncate(5);
    worst.sort_by(|a, b| a.at.total_cmp(&b.at));
    for stutter in worst {
        let why = unusual(samples, stutter.at);
        lines.push(format!(
            "Stutter at {}: {:.0} ms. {}.",
            clock(stutter.at),
            stutter.ms,
            if why.is_empty() { "Nothing else on the PC stood out".to_owned() } else { format!("At that moment {}", why.join(", ")) }
        ));
    }
    lines
}

#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct View {
    recording: bool,
    live: Option<Sample>,
    /// The file's name and its summary: of this recording, or the last one.
    name: Option<String>,
    lines: Vec<String>,
    problem: Option<String>,
}

static VIEW: LazyLock<Mutex<View>> = LazyLock::new(Mutex::default);

fn show(change: impl FnOnce(&mut View)) {
    change(&mut VIEW.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
}

/// `logs` beside `run`, where the test scripts keep theirs too.
pub(crate) fn folder(base: &Path) -> PathBuf {
    crate::updater::local::folder().map_or_else(|| base.join("logs"), |home| home.join("logs"))
}

/// For the Logs page. Before the first recording of this session, the newest summary on disk.
pub(crate) fn view(base: &Path) -> View {
    let mut view = VIEW.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
    if view.name.is_none() {
        let newest = fs::read_dir(folder(base))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| name.starts_with("pc-") && name.ends_with(".txt"))
            .max();
        if let Some(name) = newest
            && let Ok(text) = fs::read_to_string(folder(base).join(&name))
        {
            view.lines = text.lines().skip_while(|line| !line.is_empty()).filter(|line| !line.is_empty()).map(str::to_owned).collect();
            view.name = Some(name.trim_end_matches(".txt").to_owned());
        }
    }
    view
}

/// One recording, from the game's start to its end.
struct Recording {
    name: String,
    csv: fs::File,
    text: PathBuf,
    head: Vec<String>,
    processor: String,
    card: String,
    samples: Vec<Sample>,
    frames: Frames,
}

impl Recording {
    fn add(&mut self, mut sample: Sample) -> std::io::Result<()> {
        sample.fps = self.frames.fps;
        sample.longest_ms = self.frames.longest.take();
        writeln!(self.csv, "{}", row(&sample))?;
        show(|view| {
            view.recording = true;
            view.live = Some(sample.clone());
            view.name = Some(self.name.clone());
        });
        self.samples.push(sample);
        Ok(())
    }

    /// Written now and then too: a PC that stops still leaves its summary.
    fn sum_up(&self, drives: &[(String, f32)]) -> std::io::Result<()> {
        let lines = summary(&self.processor, &self.card, drives, &self.samples, &self.frames);
        fs::write(&self.text, format!("{}\r\n\r\n{}\r\n", self.head.join("\r\n"), lines.join("\r\n")))?;
        show(|view| view.lines = lines);
        Ok(())
    }
}

/// Watches for the game for as long as the launcher is open.
pub(crate) fn start(base: PathBuf) {
    #[cfg(windows)]
    let _ = std::thread::Builder::new().name("pc-log".into()).spawn(move || sampler::watch(&base));
    #[cfg(not(windows))]
    let _ = base;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(at: f32) -> Sample {
        Sample {
            at,
            cpu: 96.0,
            busiest_thread: 99.0,
            game: 70.0,
            programs: vec![("Discord".into(), 12.0), ("chrome".into(), 9.0), ("MsMpEng".into(), 3.0)],
            ram_free_gb: 5.0,
            ram_total_gb: 24.0,
            commit_gb: 30.0,
            commit_limit_gb: 48.0,
            game_ram_gb: 9.0,
            disks: vec![Disk { name: "C:".into(), busy: 12.0, read_ms: 2.0, ..Disk::default() }],
            gpu: Some(Gpu { load: 80.0, used_gb: 6.9, total_gb: 8.0, temperature: 71.0, watts: 200.0, watts_limit: 290.0, ..Gpu::default() }),
            speed: Some(104.0),
            ..Sample::default()
        }
    }

    #[test]
    fn the_games_own_lines_give_its_rate_and_stutters() {
        let mut frames = Frames::default();
        frames.line("INFO larp_gpu::host: 892.9 fps, 1.1 ms/frame (0.1 ms preparing), 1 draws/frame; dropped", 1.0);
        assert!(frames.rates.is_empty() && frames.fps == Some(892.9));
        frames.line("WARN larp_gpu::host: hitch: frame interval exceeded threshold dt_ms=647.7 present_ms=1.4", 2.0);
        assert!(frames.stutters.is_empty());
        frames.line("[stdout] INFO larp_gpu::host: 18.4 fps, 54.3 ms/frame (9 ms preparing), 7120 draws/frame; dropped", 6.0);
        frames.line("WARN larp_gpu::host: hitch: frame interval exceeded threshold dt_ms=206.2 present_ms=1.4", 7.0);
        frames.line("WARN larp_gpu::host: hitch: frame interval exceeded threshold dt_ms=85.9 present_ms=1.4", 8.0);
        assert_eq!(frames.rates, [18.4]);
        assert_eq!(frames.stutters, [Stutter { at: 7.0, ms: 206.2 }]);
        frames.line("nothing here: fps, ms/frame", 9.0);
        assert_eq!(frames.fps, Some(18.4));
    }

    #[test]
    fn a_growing_log_is_read_line_by_line() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("a.log");
        fs::write(&path, "old\none").unwrap();
        let mut tail = Tail::new(path.clone(), 4);
        let mut seen = Vec::new();
        tail.read(|line| seen.push(line.trim().to_owned()));
        assert!(seen.is_empty());
        fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b" two\nthree\n").unwrap();
        tail.read(|line| seen.push(line.trim().to_owned()));
        assert_eq!(seen, ["one two", "three"]);
        fs::write(&path, "new\n").unwrap();
        tail.read(|line| seen.push(line.trim().to_owned()));
        assert_eq!(seen.last().unwrap(), "new");
    }

    #[test]
    fn every_row_has_every_column() {
        let columns = HEADER.split(',').count();
        assert_eq!(row(&sample(2.0)).split(',').count(), columns);
        assert_eq!(row(&Sample::default()).split(',').count(), columns);
        let mut odd = sample(4.0);
        odd.programs = vec![("a,b|c:d".into(), 1.0)];
        assert_eq!(row(&odd).split(',').count(), columns);
    }

    #[test]
    fn the_summary_names_what_held_the_game_back_and_why_it_stuttered() {
        let mut samples: Vec<_> = (0..60).map(|i| sample(i as f32 * 2.0)).collect();
        samples[30].disks[0] = Disk { name: "C:".into(), busy: 100.0, read_ms: 90.0, ..Disk::default() };
        let mut frames = Frames { rates: vec![18.0; 24], ..Frames::default() };
        frames.stutters = vec![Stutter { at: 60.0, ms: 206.0 }, Stutter { at: 90.0, ms: 120.0 }];
        let lines = summary("Ryzen", "RTX", &[("C:".into(), 9.0)], &samples, &frames);
        let all = lines.join("\n");
        assert!(all.contains("18.0 fps on average"), "{all}");
        assert!(all.contains("The game used 70%, everything else 26% (Discord 12%, chrome 9%, MsMpEng 3%)"), "{all}");
        assert!(all.contains("the processor (100% of the time)"), "{all}");
        assert!(all.contains("the virus scanner (MsMpEng) used 3%") && all.contains("C: has only 9 GB free"), "{all}");
        assert!(all.contains("Stutter at 1:00: 206 ms. At that moment C: was 100% busy (reading 0 and writing 0.0 MB a second; a read took 90 ms, a write 0 ms)"), "{all}");
        assert!(all.contains("Stutter at 1:30: 120 ms. At that moment the processor was completely full"), "{all}");
        assert_eq!(summary("", "", &[], &[], &Frames::default()).len(), 1);
    }
}
