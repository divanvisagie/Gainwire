//! The sound card side: listing devices, and the engine that takes the
//! guitar from an input device, runs the rig, and plays it on an output
//! device. Two cpal streams on PipeWire, joined by a lock-free ring
//! (ADR-0003).

use crate::dsp::{BLOCK, Plan};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample, StreamConfig};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Which devices to use, as saved in the config.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// cpal device ids; `None` is the system default.
    pub input: Option<String>,
    pub output: Option<String>,
    /// The input channel the guitar is plugged into, from 0.
    pub channel: u16,
    /// Frames per callback.
    pub buffer: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { input: None, output: None, channel: 0, buffer: 128 }
    }
}

pub const BUFFER_SIZES: [u32; 5] = [32, 64, 128, 256, 512];

#[derive(Clone, Debug)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub channels: u16,
}

#[derive(Clone, Debug, Default)]
pub struct Devices {
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
}

/// Lists the devices. Slow on some systems, so the app calls it off the UI thread.
pub fn devices() -> Devices {
    let host = cpal::default_host();
    let list = |devices: Option<Vec<cpal::Device>>, input: bool| -> Vec<Device> {
        devices
            .unwrap_or_default()
            .into_iter()
            .filter_map(|d| {
                let config = if input { d.default_input_config() } else { d.default_output_config() };
                Some(Device {
                    id: d.id().ok()?.to_string(),
                    name: d.description().map(|n| n.name().to_string()).unwrap_or_else(|_| "Unnamed device".into()),
                    channels: config.ok()?.channels(),
                })
            })
            .collect()
    };
    Devices {
        inputs: list(host.input_devices().ok().map(Iterator::collect), true),
        outputs: list(host.output_devices().ok().map(Iterator::collect), false),
    }
}

/// What the UI sends the audio thread.
pub enum Command {
    Plan(Box<Plan>),
    Knob { id: u32, index: usize, value: f32 },
    Switch { id: u32, index: usize, value: usize },
    Bypass { id: u32, on: bool },
}

/// Levels and trouble, written by the audio thread, read by the UI.
#[derive(Default)]
pub struct Meters {
    /// Peaks since the UI last looked, as `f32` bits (positive floats sort as their bits do).
    input: AtomicU32,
    output: AtomicU32,
    /// Callbacks that found too little input waiting.
    pub dropouts: AtomicU32,
    pub clipped: AtomicBool,
}

impl Meters {
    fn peak(slot: &AtomicU32, samples: &[f32]) {
        let peak = samples.iter().fold(0f32, |m, x| m.max(x.abs()));
        slot.fetch_max(peak.to_bits(), Ordering::Relaxed);
    }

    /// The peaks since the last call, input then output.
    pub fn take(&self) -> (f32, f32) {
        let take = |slot: &AtomicU32| f32::from_bits(slot.swap(0, Ordering::Relaxed));
        (take(&self.input), take(&self.output))
    }
}

pub struct Engine {
    _input: cpal::Stream,
    _output: cpal::Stream,
    commands: rtrb::Producer<Command>,
    /// Plans the audio thread is done with, to drop here.
    trash: rtrb::Consumer<Box<Plan>>,
    /// Input and output samples, for the visualiser.
    pub taps: rtrb::Consumer<[f32; 2]>,
    pub rate: u32,
    pub buffer: u32,
    pub input_name: String,
    pub output_name: String,
    pub meters: Arc<Meters>,
    /// A stream error, such as the device being unplugged.
    pub error: Arc<Mutex<Option<String>>>,
}

fn find(host: &cpal::Host, id: Option<&str>, input: bool) -> Result<cpal::Device, String> {
    let default = || if input { host.default_input_device() } else { host.default_output_device() };
    let device = match id {
        Some(id) => id.parse().ok().and_then(|id| host.device_by_id(&id)).or_else(default),
        None => default(),
    };
    device.ok_or_else(|| format!("No {} device", if input { "input" } else { "output" }))
}

fn name(device: &cpal::Device) -> String {
    device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "Unnamed device".into())
}

impl Engine {
    /// Opens both devices and starts the rig. `plan` must hold every processor.
    pub fn start(settings: &Settings, plan: impl FnOnce(f32) -> Plan) -> Result<Engine, String> {
        let host = cpal::default_host();
        let input = find(&host, settings.input.as_deref(), true)?;
        let output = find(&host, settings.output.as_deref(), false)?;
        let out_config = output.default_output_config().map_err(|e| format!("Output: {e}"))?;
        let in_config = input.default_input_config().map_err(|e| format!("Input: {e}"))?;
        let rate = out_config.sample_rate();
        let buffer = cpal::BufferSize::Fixed(settings.buffer);
        let in_stream_config = StreamConfig { channels: in_config.channels(), sample_rate: rate, buffer_size: buffer };
        let out_stream_config =
            StreamConfig { channels: out_config.channels(), sample_rate: rate, buffer_size: buffer };
        let channel = settings.channel.min(in_config.channels().saturating_sub(1)) as usize;

        let meters = Arc::new(Meters::default());
        let error = Arc::new(Mutex::new(None));
        // Room for a few callbacks of guitar, primed with one of silence so the
        // output doesn't start short.
        let (mut ring_in, ring_out) = rtrb::RingBuffer::new((settings.buffer as usize * 8).max(BLOCK * 4));
        for _ in 0..settings.buffer {
            let _ = ring_in.push(0.0);
        }
        let (commands, command_rx) = rtrb::RingBuffer::new(1024);
        let (trash_tx, trash) = rtrb::RingBuffer::new(64);
        let (taps_tx, taps) = rtrb::RingBuffer::new(16384);

        let on_error = |error: &Arc<Mutex<Option<String>>>| {
            let error = error.clone();
            move |e: cpal::Error| {
                if let Ok(mut slot) = error.lock() {
                    *slot = Some(e.to_string());
                }
            }
        };
        let timeout = Some(Duration::from_secs(3));

        let in_meters = meters.clone();
        let input_stream = match in_config.sample_format() {
            SampleFormat::F32 => input.build_input_stream(
                in_stream_config,
                capture::<f32>(ring_in, channel, in_stream_config.channels as usize, in_meters),
                on_error(&error),
                timeout,
            ),
            SampleFormat::I16 => input.build_input_stream(
                in_stream_config,
                capture::<i16>(ring_in, channel, in_stream_config.channels as usize, in_meters),
                on_error(&error),
                timeout,
            ),
            SampleFormat::I32 => input.build_input_stream(
                in_stream_config,
                capture::<i32>(ring_in, channel, in_stream_config.channels as usize, in_meters),
                on_error(&error),
                timeout,
            ),
            format => return Err(format!("Input sample format {format} isn't supported yet")),
        }
        .map_err(|e| format!("Input: {e}"))?;

        let player = Player {
            ring: ring_out,
            target: settings.buffer as usize * 2,
            commands: command_rx,
            trash: trash_tx,
            taps: taps_tx,
            plan: Box::new(plan(rate as f32)),
            meters: meters.clone(),
            channels: out_stream_config.channels as usize,
            input: [0.0; BLOCK],
            output: [0.0; BLOCK],
        };
        let output_stream = match out_config.sample_format() {
            SampleFormat::F32 => {
                output.build_output_stream(out_stream_config, play::<f32>(player), on_error(&error), timeout)
            }
            SampleFormat::I16 => {
                output.build_output_stream(out_stream_config, play::<i16>(player), on_error(&error), timeout)
            }
            SampleFormat::I32 => {
                output.build_output_stream(out_stream_config, play::<i32>(player), on_error(&error), timeout)
            }
            format => return Err(format!("Output sample format {format} isn't supported yet")),
        }
        .map_err(|e| format!("Output: {e}"))?;

        input_stream.play().map_err(|e| format!("Input: {e}"))?;
        output_stream.play().map_err(|e| format!("Output: {e}"))?;
        let actual = output_stream.buffer_size().unwrap_or(settings.buffer);
        Ok(Engine {
            input_name: name(&input),
            output_name: name(&output),
            _input: input_stream,
            _output: output_stream,
            commands,
            trash,
            taps,
            rate,
            buffer: actual,
            meters,
            error,
        })
    }

    /// Sends a command; false if the audio thread is too far behind to take it.
    pub fn send(&mut self, command: Command) -> bool {
        self.commands.push(command).is_ok()
    }

    /// Drops the plans the audio thread has finished with.
    pub fn collect(&mut self) {
        while self.trash.pop().is_ok() {}
    }

    /// Round-trip latency of the buffers we control: the input ring's target
    /// plus one output callback.
    pub fn latency_ms(&self) -> f32 {
        self.buffer as f32 * 3.0 / self.rate as f32 * 1000.0
    }
}

fn capture<T>(
    mut ring: rtrb::Producer<f32>,
    channel: usize,
    channels: usize,
    meters: Arc<Meters>,
) -> impl FnMut(&[T], &cpal::InputCallbackInfo) + Send + 'static
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let mut peak = 0f32;
    move |data, _| {
        for frame in data.chunks(channels) {
            let x = frame.get(channel).copied().unwrap_or(T::EQUILIBRIUM).to_sample::<f32>();
            peak = peak.max(x.abs());
            // Full means the output has stopped asking: drop the guitar, not the UI.
            let _ = ring.push(x);
        }
        Meters::peak(&meters.input, &[peak]);
        peak = 0.0;
    }
}

/// The output callback's state.
struct Player {
    ring: rtrb::Consumer<f32>,
    /// How much input to keep waiting, in frames: more is latency, less is dropouts.
    target: usize,
    commands: rtrb::Consumer<Command>,
    trash: rtrb::Producer<Box<Plan>>,
    /// To the visualiser; when it's full (the window is hidden), samples are dropped.
    taps: rtrb::Producer<[f32; 2]>,
    plan: Box<Plan>,
    meters: Arc<Meters>,
    channels: usize,
    input: [f32; BLOCK],
    output: [f32; BLOCK],
}

impl Player {
    fn apply(&mut self) {
        while let Ok(command) = self.commands.pop() {
            match command {
                Command::Plan(mut plan) => {
                    plan.adopt(&mut self.plan);
                    let old = std::mem::replace(&mut self.plan, plan);
                    // If the UI isn't emptying the trash, this frees here: rare, and only a glitch.
                    let _ = self.trash.push(old);
                }
                Command::Knob { id, index, value } => {
                    if let Some(p) = self.plan.step_mut(id).and_then(|s| s.processor.as_mut()) {
                        p.set_knob(index, value);
                    }
                }
                Command::Switch { id, index, value } => {
                    if let Some(p) = self.plan.step_mut(id).and_then(|s| s.processor.as_mut()) {
                        p.set_switch(index, value);
                    }
                }
                Command::Bypass { id, on } => {
                    if let Some(step) = self.plan.step_mut(id) {
                        step.bypass = on;
                    }
                }
            }
        }
    }

    fn fill<T: SizedSample + FromSample<f32>>(&mut self, data: &mut [T]) {
        self.apply();
        let frames = data.len() / self.channels;
        // The input and output clocks drift apart: drop what's piled up past the
        // target, so latency doesn't creep up.
        let waiting = self.ring.slots();
        if waiting > self.target + frames
            && let Ok(chunk) = self.ring.read_chunk(waiting - self.target)
        {
            chunk.commit_all();
        }
        let mut short = false;
        for chunk in data.chunks_mut(BLOCK * self.channels) {
            let n = chunk.len() / self.channels;
            for x in &mut self.input[..n] {
                *x = self.ring.pop().unwrap_or_else(|_| {
                    short = true;
                    0.0
                });
            }
            self.plan.process(&self.input[..n], &mut self.output[..n]);
            Meters::peak(&self.meters.output, &self.output[..n]);
            for (i, o) in self.input[..n].iter().zip(&self.output[..n]) {
                let _ = self.taps.push([*i, *o]);
            }
            for (frame, y) in chunk.chunks_mut(self.channels).zip(&self.output[..n]) {
                if y.abs() > 1.0 {
                    self.meters.clipped.store(true, Ordering::Relaxed);
                }
                let y = y.clamp(-1.0, 1.0).to_sample::<T>();
                frame.fill(y);
            }
        }
        if short {
            self.meters.dropouts.fetch_add(1, Ordering::Relaxed);
        }
    }
}

fn play<T>(mut player: Player) -> impl FnMut(&mut [T], &cpal::OutputCallbackInfo) + Send + 'static
where
    T: SizedSample + FromSample<f32>,
{
    move |data, _| player.fill(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{Graph, Kind};

    /// Opens the real default devices for a second, with the Output at
    /// -60 dB so nothing feeds back. `make test-audio`.
    #[test]
    #[ignore]
    fn the_engine_runs_on_the_default_devices() {
        let mut graph = Graph::default();
        for node in &mut graph.nodes {
            if node.kind == Kind::Output {
                node.knobs[0] = -60.0;
            }
        }
        let mut engine = Engine::start(&Settings::default(), |rate| Plan::new(&graph, rate, |_| true)).expect("start");
        std::thread::sleep(Duration::from_millis(300));
        assert!(engine.send(Command::Plan(Box::new(Plan::new(&graph, engine.rate as f32, |_| false)))));
        std::thread::sleep(Duration::from_millis(700));
        engine.collect();
        assert!(engine.error.lock().unwrap().is_none());
        println!(
            "{} → {} at {} Hz, {} frames, {} dropouts",
            engine.input_name,
            engine.output_name,
            engine.rate,
            engine.buffer,
            engine.meters.dropouts.load(Ordering::Relaxed)
        );
    }
}
