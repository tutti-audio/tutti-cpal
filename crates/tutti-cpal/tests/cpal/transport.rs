//! The `transport` example's player, on the fake device.

#[path = "../../examples/transport/player.rs"]
mod player;

use crate::fake::Fake;
use player::Player;
use std::time::Duration;
use tutti_cpal::tutti_audio_device::StreamConfig;
use tutti_cpal::tutti_audio_device::tutti_buffers::{ChannelCount, SampleFormat};
use tutti_cpal::tutti_audio_device::tutti_graph::SampleRate;
use tutti_timeline::{At, Command, LoopRegion, StopMode};
use tutti_units::{Beat, Frame};

/// The frames of each callback.
const PERIOD: usize = 480;
/// The frames of a beat at 120 a minute.
const BEAT: usize = 24_000;

struct Rig {
    fake: Fake,
    player: Player,
    heard: Vec<f32>,
}

impl Rig {
    fn new() -> Self {
        let fake = Fake::new();
        fake.set_buffer_size(PERIOD as u32);
        let config = StreamConfig {
            channels: ChannelCount::MONO,
            sample_rate: SampleRate::HZ_48000,
            format: SampleFormat::F32,
            buffer_size: None,
        };
        let player = Player::open(&fake.device(), config).unwrap();
        Self {
            fake,
            player,
            heard: Vec::new(),
        }
    }

    /// `callbacks` callbacks, the app's tick after each.
    fn run(&mut self, callbacks: usize) {
        for _ in 0..callbacks {
            let mut buffer = [0.0_f32; PERIOD];
            self.fake
                .output(&mut buffer, Duration::ZERO, Duration::ZERO);
            self.heard.extend_from_slice(&buffer);
            self.player.tick();
        }
    }

    /// The first frame at or after `from` that is not silent.
    fn onset(&self, from: usize) -> usize {
        from + self.heard[from..].iter().position(|&s| s != 0.0).unwrap()
    }
}

/// A click's first sample is where its sine starts, so it may be silent.
fn starts_on(onset: usize, frame: usize) -> bool {
    (frame..frame + 3).contains(&onset)
}

#[test]
fn a_command_takes_effect_one_callback_after_the_newest_frame() {
    let mut rig = Rig::new();
    rig.player
        .send(Command::Play { at: At::NextBlock })
        .unwrap();
    rig.run(120);
    let first = rig.onset(0);
    assert!(starts_on(first, PERIOD), "{first}");
    let second = rig.onset(PERIOD + BEAT / 2);
    assert!(starts_on(second, PERIOD + BEAT), "{second}");

    // While playing: a stop, then a play from beat 0 once the last click has rung out.
    let stop = Command::Stop {
        at: At::NextBlock,
        mode: StopMode::Stop,
    };
    rig.player.send(stop).unwrap();
    rig.run(100);
    let sent = rig.heard.len();
    rig.player
        .send(Command::Play { at: At::NextBlock })
        .unwrap();
    rig.run(20);
    let again = rig.onset(sent - 50 * PERIOD);
    assert!(starts_on(again, sent + PERIOD), "{again} {sent}");
    // Each change here is due on the first frame of a callback, and was followed on it.
    assert_eq!(rig.player.late(), (0, 0));
    assert_eq!(rig.player.status().next_frame.get(), rig.heard.len() as u64);
}

#[test]
fn an_app_that_ticks_can_send_more_commands_than_the_queue_holds() {
    let mut rig = Rig::new();
    let region = LoopRegion::new(Beat::new(0.0), Beat::new(4.0)).unwrap();
    for n in 0..100 {
        let command = Command::Loop {
            region: (n % 2 == 0).then_some(region),
            at: At::NextBlock,
        };
        rig.player.send(command).unwrap();
        rig.run(2);
    }
    assert_eq!(rig.player.late(), (0, 0));
}

#[test]
fn a_command_timed_at_a_frame_reaches_the_clicks_on_it() {
    let mut rig = Rig::new();
    let frame = 3 * PERIOD + 100;
    let at = At::Frame(Frame::new(frame as u64));
    rig.player.send(Command::Play { at }).unwrap();
    rig.run(20);
    let first = rig.onset(0);
    assert!(starts_on(first, frame), "{first}");
    assert_eq!(rig.player.late(), (0, 0));
}
