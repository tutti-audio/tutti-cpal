//! Plays a metronome on the default output for about twenty seconds, while a script starts
//! it, loops two bars, jumps back to the start, speeds it up and stops it. Each command is
//! printed as it is sent.
//!
//! `cargo run --example transport`

mod player;

use player::Player;
use std::error::Error;
use std::thread;
use std::time::Duration;
use tutti_cpal::cpal;
use tutti_cpal::cpal::traits::{DeviceTrait, HostTrait};
use tutti_tempo::TempoMap;
use tutti_timeline::{At, Command, LoopRegion, StopMode};
use tutti_units::{Beat, Bpm};

fn main() -> Result<(), Box<dyn Error>> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("no output device")?;
    let supported = device.default_output_config()?;
    let mut player = Player::open(&device, supported.config(), supported.sample_format())?;

    let two_bars = LoopRegion::new(Beat::new(0.0), Beat::new(8.0)).ok_or("no loop")?;
    let faster = TempoMap::constant(Bpm::new(150.0).ok_or("no tempo")?);
    // Each command, and how long to let the transport run after it.
    let script = [
        (Command::Play { at: At::NextBlock }, 4),
        (
            Command::Loop {
                region: Some(two_bars),
                at: At::NextBar,
            },
            8,
        ),
        (
            Command::Seek {
                to: Beat::new(0.0),
                at: At::NextBar,
            },
            3,
        ),
        (
            Command::Tempo {
                map: faster,
                at: At::NextBar,
            },
            5,
        ),
        (
            Command::Stop {
                at: At::NextBar,
                mode: StopMode::Stop,
            },
            3,
        ),
    ];
    for (command, seconds) in script {
        println!("{command:?}");
        player.send(command)?;
        for _ in 0..seconds * 100 {
            thread::sleep(Duration::from_millis(10));
            player.tick();
        }
    }
    let (late_commands, lost_changes) = player.late();
    println!(
        "{} frames, {late_commands} late commands, {lost_changes} changes told too late",
        player.status().frames
    );
    Ok(())
}
