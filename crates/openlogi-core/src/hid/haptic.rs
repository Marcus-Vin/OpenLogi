//! A haptic pulse a client asks the agent to play — pure data, no I/O.
//!
//! The HID++ `0x19b0` play that carries it lives in
//! `openlogi_device::write::haptic`, which knows the firmware waveform IDs;
//! the agent converts at that boundary.

use serde::{Deserialize, Serialize};

/// One of the waveforms HID++ `0x19b0 HapticFeedback` plays, named as the
/// firmware names them.
///
/// Variant order is wire format: append only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HapticPulse {
    /// A light tick: the Actions Ring plays it when the highlighted slot
    /// changes.
    SubtleCollision,
    /// A confirmation pulse: the Actions Ring plays it when an action runs.
    DampStateChange,
    /// A short, sharp state-change pulse.
    SharpStateChange,
    /// A sharp collision pulse.
    SharpCollision,
    /// A damp collision pulse.
    DampCollision,
    /// A cheerful alert pattern.
    HappyAlert,
    /// An insistent alert pattern.
    AngryAlert,
    /// A "task completed" pattern.
    Completed,
    /// A square-wave buzz.
    Square,
    /// Quick taps that swell into a longer buzz.
    Wave,
    /// Two strong pulses, a pause, then four weak ones.
    Firework,
    /// Four strong pulses at short intervals.
    Mad,
    /// Three strong knocks.
    Knock,
    /// The "shave and a haircut" rhythm.
    Jingle,
    /// Two long, soft buzzes, like a phone ringing.
    Ringing,
    /// The lightest collision pulse.
    WhisperCollision,
}
