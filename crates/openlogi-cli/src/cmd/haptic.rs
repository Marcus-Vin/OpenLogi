//! `openlogi haptic` — play HID++ `0x19b0` haptic feedback on a mouse through
//! the running agent, for scripts and other apps.

use std::io::{self, Write};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use clap::{Args, Subcommand, ValueEnum};
use openlogi_core::hid::{HapticPulse, WriteError};
use openlogi_ipc::AgentClient;
use openlogi_ipc::client::ConnectError;
use tarpc::context;

use crate::agent::{self, CallFailure};

/// The most waveforms one `play` runs.
const MAX_SEQUENCE: usize = 16;

/// The longest pause `--gap-ms` accepts.
const MAX_GAP_MS: u64 = 5_000;

#[derive(Debug, Args)]
#[command(
    after_help = "Requires a running, compatible OpenLogi agent in the same OPENLOGI_PROFILE. No direct hardware fallback. Without --device, selects only one online device with measured haptic feedback (HID++ 0x19b0). Ambiguous matches are refused."
)]
pub struct HapticArgs {
    /// Select exactly one online device by a case-insensitive name substring.
    #[arg(long, value_name = "NAME", global = true)]
    pub device: Option<String>,

    #[command(subcommand)]
    pub action: HapticAction,
}

#[derive(Debug, Subcommand)]
pub enum HapticAction {
    /// Play a haptic pulse now, or a short sequence of them.
    #[command(
        after_help = "Each waveform is a name or the firmware id the name gives (0-14, 27); a device plays only the ids it advertises. Several waveforms play in order, each after the previous one has reached the device.\n\nExample: openlogi haptic play 0 0 0 9 --gap-ms 10,10,50"
    )]
    Play {
        /// Waveforms to play, in order.
        #[arg(
            value_enum,
            value_name = "WAVEFORM",
            default_values_t = [Waveform::Tick],
            num_args = 1..=MAX_SEQUENCE
        )]
        waveforms: Vec<Waveform>,

        /// Milliseconds to wait after each waveform reaches the device before
        /// the next one: one value for every gap, or one per gap.
        #[arg(
            long = "gap-ms",
            value_name = "MS",
            value_delimiter = ',',
            value_parser = clap::value_parser!(u64).range(0..=MAX_GAP_MS)
        )]
        gaps_ms: Vec<u64>,
    },
}

/// The waveforms a script can ask for: `tick` and `confirm` by what they feel
/// like, the rest by the firmware's names, each also by its firmware id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Waveform {
    /// A light tick, as when the Actions Ring highlights another slot.
    Tick,
    /// A firmer confirmation pulse, as when an Actions Ring action runs.
    Confirm,
    /// Id 0: a short, sharp state-change pulse.
    #[value(alias = "0")]
    SharpStateChange,
    /// Id 1: the same pulse as `confirm`.
    #[value(alias = "1")]
    DampStateChange,
    /// Id 2: a sharp collision pulse.
    #[value(alias = "2")]
    SharpCollision,
    /// Id 3: a damp collision pulse.
    #[value(alias = "3")]
    DampCollision,
    /// Id 4: the same pulse as `tick`.
    #[value(alias = "4")]
    SubtleCollision,
    /// Id 5: a cheerful alert pattern.
    #[value(alias = "5")]
    HappyAlert,
    /// Id 6: an insistent alert pattern.
    #[value(alias = "6")]
    AngryAlert,
    /// Id 7: a "task completed" pattern.
    #[value(alias = "7")]
    Completed,
    /// Id 8: a square-wave buzz.
    #[value(alias = "8")]
    Square,
    /// Id 9: quick taps that swell into a longer buzz.
    #[value(alias = "9")]
    Wave,
    /// Id 10: two strong pulses, a pause, then four weak ones.
    #[value(alias = "10")]
    Firework,
    /// Id 11: four strong pulses at short intervals.
    #[value(alias = "11")]
    Mad,
    /// Id 12: three strong knocks.
    #[value(alias = "12")]
    Knock,
    /// Id 13: the "shave and a haircut" rhythm.
    #[value(alias = "13")]
    Jingle,
    /// Id 14: two long, soft buzzes, like a phone ringing.
    #[value(alias = "14")]
    Ringing,
    /// Id 27: the lightest collision pulse.
    #[value(alias = "27")]
    WhisperCollision,
}

impl Waveform {
    pub(crate) fn pulse(self) -> HapticPulse {
        match self {
            Self::Tick | Self::SubtleCollision => HapticPulse::SubtleCollision,
            Self::Confirm | Self::DampStateChange => HapticPulse::DampStateChange,
            Self::SharpStateChange => HapticPulse::SharpStateChange,
            Self::SharpCollision => HapticPulse::SharpCollision,
            Self::DampCollision => HapticPulse::DampCollision,
            Self::HappyAlert => HapticPulse::HappyAlert,
            Self::AngryAlert => HapticPulse::AngryAlert,
            Self::Completed => HapticPulse::Completed,
            Self::Square => HapticPulse::Square,
            Self::Wave => HapticPulse::Wave,
            Self::Firework => HapticPulse::Firework,
            Self::Mad => HapticPulse::Mad,
            Self::Knock => HapticPulse::Knock,
            Self::Jingle => HapticPulse::Jingle,
            Self::Ringing => HapticPulse::Ringing,
            Self::WhisperCollision => HapticPulse::WhisperCollision,
        }
    }

    /// The name the command line spells it with.
    pub(crate) fn name(self) -> String {
        self.to_possible_value()
            .map_or_else(|| format!("{self:?}"), |value| value.get_name().to_owned())
    }
}

/// The pause after each waveform but the last: none, one for all, or one
/// per gap.
fn gaps(waveforms: usize, gaps_ms: &[u64]) -> Result<Vec<Duration>> {
    let between = waveforms.saturating_sub(1);
    let gaps = match gaps_ms {
        [] => vec![0; between],
        [one] => vec![*one; between],
        each if each.len() == between => each.to_vec(),
        each => bail!(
            "--gap-ms has {} values for {between} gaps between {waveforms} waveforms; give one value, or one per gap",
            each.len()
        ),
    };
    Ok(gaps.into_iter().map(Duration::from_millis).collect())
}

/// What automatic selection looks for, and what a refusal names.
const HAPTICS: agent::Feature = agent::Feature {
    noun: "haptic",
    measured: |caps| caps.haptic_feedback,
    missing: "HID++ haptic feedback (0x19b0)",
};

pub async fn run(args: HapticArgs) -> Result<()> {
    let connection = agent::connect().await;
    execute(args, connection, &mut io::stdout()).await
}

/// The connection result and output sink are parameters so tests reach the
/// whole path without a socket, an agent, or hardware.
async fn execute(
    args: HapticArgs,
    connection: Result<AgentClient, ConnectError>,
    out: &mut impl Write,
) -> Result<()> {
    let HapticAction::Play { waveforms, gaps_ms } = args.action;
    let gaps = gaps(waveforms.len(), &gaps_ms)?;
    let client = connection.context(
        "haptic requires a running, compatible OpenLogi agent; start the matching OpenLogi build with the same OPENLOGI_PROFILE (no direct hardware fallback)",
    )?;
    let snapshot = agent::snapshot(&client).await?;
    let (route, name) = agent::select_device(&snapshot, args.device.as_deref(), &HAPTICS)?;
    let count = waveforms.len();
    for (position, waveform) in waveforms.iter().enumerate() {
        // Each play waits for the agent's answer, so the next one never
        // supersedes it in the agent's single-flight worker.
        agent::call(client.play_haptic(context::current(), route.clone(), waveform.pulse()))
            .await
            .map_err(|failure| match failure {
                CallFailure::TimedOut => anyhow!("agent haptic call timed out"),
                CallFailure::Disconnected => anyhow!("agent disconnected during haptic call"),
            })?
            .map_err(|error| match error {
                WriteError::WriteSuperseded { .. } => {
                    anyhow!("a newer haptic replaced this one before it played")
                }
                error => anyhow!(error),
            })
            .with_context(|| match count {
                1 => format!("play {} on {name}", waveform.name()),
                _ => format!(
                    "play {} ({} of {count}) on {name}",
                    waveform.name(),
                    position + 1
                ),
            })?;
        if let Some(gap) = gaps.get(position).filter(|gap| !gap.is_zero()) {
            tokio::time::sleep(*gap).await;
        }
    }
    let played: Vec<_> = waveforms.iter().map(|waveform| waveform.name()).collect();
    writeln!(out, "played {} on {name} ({route})", played.join(", "))?;
    Ok(())
}

#[cfg(test)]
mod tests;
