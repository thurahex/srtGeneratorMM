use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{bail, Context, Result};
use ort::{session::Session, value::Tensor};

use crate::captions::{write_cues, RATE};
use crate::gemini::{self, Gemini};
const WINDOW: usize = 12 * RATE;
const MIN_AUDIO: usize = RATE / 2;

pub enum Event {
    Working(String),
    Progress { seconds: f64, total: Option<f64> },
    Correcting { done: usize, total: usize },
    Saved { path: PathBuf, cues: usize },
    ApiTestPassed,
    Cancelled,
    Failed(String),
}

pub struct Engine {
    session: Option<Session>,
    vocab: Vec<String>,
    runtime: PathBuf,
}

impl Engine {
    pub fn new(runtime: PathBuf) -> Self {
        Self {
            session: None,
            vocab: Vec::new(),
            runtime,
        }
    }

    fn load(&mut self) -> Result<()> {
        if self.session.is_some() {
            return Ok(());
        }
        for name in [
            "onnxruntime.dll",
            "freococo.onnx",
            "vocab.json",
            "ffmpeg.exe",
        ] {
            if !self.runtime.join(name).is_file() {
                bail!("Missing {name}. Run Setup.ps1 or place the runtime folder beside the app.");
            }
        }

        let names: std::collections::HashMap<String, usize> =
            serde_json::from_reader(std::fs::File::open(self.runtime.join("vocab.json"))?)?;
        let mut vocab = vec![String::new(); names.len()];
        for (token, id) in names {
            let slot = vocab
                .get_mut(id)
                .context("Unexpected model vocabulary ID")?;
            *slot = token;
        }
        ort::init_from(self.runtime.join("onnxruntime.dll").to_string_lossy()).commit()?;
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 6));
        let session = Session::builder()?
            .with_intra_threads(threads)?
            .commit_from_file(self.runtime.join("freococo.onnx"))?;
        self.vocab = vocab;
        self.session = Some(session);
        Ok(())
    }

    pub fn transcribe(
        &mut self,
        input: &Path,
        output: &Path,
        cancel: &AtomicBool,
        correction: Option<&Gemini>,
        report: impl Fn(Event),
    ) -> Result<Event> {
        report(Event::Working("Loading the Myanmar speech model…".into()));
        self.load().context("Could not load the speech model")?;
        if cancel.load(Ordering::Relaxed) {
            return Ok(Event::Cancelled);
        }
        report(Event::Working("Opening the audio track…".into()));
        let total = duration(&self.runtime, input);
        let diagnostics = tempfile::tempfile()?;
        let mut decoder = Decoder(
            hidden_command(self.runtime.join("ffmpeg.exe"))
                .args([
                    "-hide_banner",
                    "-loglevel",
                    "error",
                    "-nostdin",
                    "-protocol_whitelist",
                    "file,pipe",
                    "-i",
                ])
                .arg(input)
                .args([
                    "-map",
                    "0:a:0",
                    "-vn",
                    "-ac",
                    "1",
                    "-ar",
                    "16000",
                    "-af",
                    "aresample=async=1:first_pts=0",
                    "-f",
                    "f32le",
                    "pipe:1",
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(diagnostics.try_clone()?)
                .spawn()
                .context("Could not start FFmpeg")?,
        );
        let mut stream = decoder
            .0
            .stdout
            .take()
            .context("Could not open decoded audio")?;
        let folder = output.parent().context("Choose an output folder")?;
        let mut srt = tempfile::NamedTempFile::new_in(folder)
            .context("Could not create a subtitle file in the output folder")?;
        let mut samples = Vec::with_capacity(WINDOW);
        let mut bytes = vec![0_u8; WINDOW * 4];
        let mut offset = 0;
        let mut count = 0;

        loop {
            if cancel.load(Ordering::Relaxed) {
                return Ok(Event::Cancelled);
            }
            let target = (WINDOW - samples.len()) * 4;
            let mut read = 0;
            while read < target {
                let amount = stream.read(&mut bytes[read..target])?;
                if amount == 0 {
                    break;
                }
                read += amount;
                if cancel.load(Ordering::Relaxed) {
                    return Ok(Event::Cancelled);
                }
            }
            samples.extend(
                bytes[..read]
                    .chunks_exact(4)
                    .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            );
            if samples.is_empty() {
                break;
            }
            let eof = read < target;
            let end = if eof {
                samples.len()
            } else {
                quiet_cut(&samples)
            };
            if samples[..end].iter().any(|sample| sample.abs() > 0.0001) {
                let mut audio = samples[..end].to_vec();
                audio.resize(audio.len().max(MIN_AUDIO), 0.0);
                let input = Tensor::from_array(([1_usize, audio.len()], audio))?;
                let session = self
                    .session
                    .as_mut()
                    .context("Speech model is unavailable")?;
                let predictions = session.run(ort::inputs![input])?;
                let (_, ids) = predictions[0].try_extract_tensor::<i64>()?;
                write_cues(&mut srt, ids, &self.vocab, offset, end, &mut count)?;
            }
            offset += end;
            samples.drain(..end);
            report(Event::Progress {
                seconds: offset as f64 / RATE as f64,
                total,
            });
            if eof {
                break;
            }
        }

        if !decoder.0.wait()?.success() {
            use std::io::{Seek, SeekFrom};
            let mut diagnostics = diagnostics;
            diagnostics.seek(SeekFrom::Start(0))?;
            let mut message = Vec::new();
            diagnostics.take(4096).read_to_end(&mut message)?;
            bail!(
                "FFmpeg could not read the audio track. {}",
                String::from_utf8_lossy(&message).trim()
            );
        }
        if cancel.load(Ordering::Relaxed) {
            return Ok(Event::Cancelled);
        }
        if count == 0 {
            bail!("No Burmese speech was recognized. No subtitle file was written.");
        }
        srt.flush()?;
        if let Some(options) = correction {
            return Self::correct(srt.path(), output, cancel, options, report);
        }
        srt.persist(output)
            .context("Could not save the subtitle file")?;
        Ok(Event::Saved {
            path: output.to_owned(),
            cues: count,
        })
    }

    pub fn correct(
        input: &Path,
        output: &Path,
        cancel: &AtomicBool,
        options: &Gemini,
        report: impl Fn(Event),
    ) -> Result<Event> {
        report(Event::Working("Preparing subtitle text for Gemini…".into()));
        match gemini::correct_file(input, output, options, cancel, |done, total| {
            report(Event::Correcting { done, total });
        })? {
            Some(cues) => Ok(Event::Saved {
                path: output.to_owned(),
                cues,
            }),
            None => Ok(Event::Cancelled),
        }
    }
}

struct Decoder(Child);

impl Drop for Decoder {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_none() {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

pub(crate) fn hidden_command(program: PathBuf) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    cmd.env_remove("GEMINI_API_KEY");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn duration(runtime: &Path, input: &Path) -> Option<f64> {
    let output = hidden_command(runtime.join("ffmpeg.exe"))
        .args([
            "-hide_banner",
            "-nostdin",
            "-protocol_whitelist",
            "file,pipe",
            "-i",
        ])
        .arg(input)
        .args(["-map", "0:a:0", "-t", "0", "-f", "null", "-"])
        .output()
        .ok()?;
    let info = String::from_utf8_lossy(&output.stderr);
    let duration = info
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("Duration: "))?
        .split(',')
        .next()?;
    let mut fields = duration.split(':');
    let hours = fields.next()?.parse::<u64>().ok()?;
    let minutes = fields.next()?.parse::<u64>().ok()?;
    let seconds = fields.next()?.parse::<f64>().ok()?;
    let total = hours as f64 * 3600.0 + minutes as f64 * 60.0 + seconds;
    (total.is_finite() && total > 0.0).then_some(total)
}

fn quiet_cut(samples: &[f32]) -> usize {
    let step = RATE / 20;
    (10 * RATE..WINDOW)
        .step_by(step)
        .min_by(|&left, &right| {
            let energy = |pos| {
                let window: &[f32] = &samples[pos - step..pos + step];
                window.iter().map(|value| value * value).sum::<f32>()
            };
            energy(left).total_cmp(&energy(right))
        })
        .unwrap_or(10 * RATE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the downloaded model, FFmpeg, and a Burmese speech fixture"]
    fn generates_srt_from_media() {
        let runtime = PathBuf::from(std::env::var_os("MYANMAR_SRT_TEST_RUNTIME").unwrap());
        let mut engine = Engine::new(runtime);
        let scratch = tempfile::tempdir().unwrap();
        for extension in ["mp3", "mp4"] {
            let input = PathBuf::from(std::env::var_os("MYANMAR_SRT_TEST_MEDIA").unwrap())
                .with_extension(extension);
            let output = scratch.path().join(format!("{extension}.srt"));
            let result = engine
                .transcribe(&input, &output, &AtomicBool::new(false), None, |_| {})
                .unwrap();
            assert!(matches!(result, Event::Saved { cues: 1.., .. }));
            let subtitles = std::fs::read_to_string(output).unwrap();
            assert!(subtitles.starts_with("1\r\n00:00:"));
            assert!(subtitles.contains(" --> "));
            for block in subtitles.trim_end().split("\r\n\r\n") {
                for line in block.lines().skip(2) {
                    assert!(!line.contains(|ch: char| ch.is_whitespace() || ch == '\u{200b}'));
                }
            }
            assert!(subtitles
                .chars()
                .any(|c| ('\u{1000}'..='\u{109f}').contains(&c)));
            println!("{extension}: {subtitles}");
        }
    }
}
