//! Voice-message waveform metadata (TD-403).
//!
//! Telegram stores a compact voice waveform in `documentAttributeAudio.waveform`
//! as up to 63 bytes, each carrying a 5-bit peak (0..=31).  The normalized
//! [`VoiceWaveform`] keeps those bytes and offers deterministic helpers for
//! converting recorded PCM peaks into the on-wire form and into display bars.

use serde::{Deserialize, Serialize};

/// Maximum number of bars accepted by Telegram's `documentAttributeAudio`.
pub const MAX_WAVEFORM_BARS: usize = 63;
/// Maximum value of one Telegram waveform byte (5-bit peak).
pub const MAX_WAVEFORM_VALUE: u8 = 31;

/// Compact voice waveform stored on a media message.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct VoiceWaveform(pub Vec<u8>);

impl VoiceWaveform {
    /// Build a normalized waveform, clamping peaks to 0..=31 and truncating to
    /// at most [`MAX_WAVEFORM_BARS`] bars.
    pub fn new(values: impl IntoIterator<Item = u8>) -> Self {
        let mut bars: Vec<u8> = values
            .into_iter()
            .take(MAX_WAVEFORM_BARS)
            .map(|value| value.min(MAX_WAVEFORM_VALUE))
            .collect();
        if bars.len() > MAX_WAVEFORM_BARS {
            bars.truncate(MAX_WAVEFORM_BARS);
        }
        Self(bars)
    }

    /// Parse raw Telegram waveform bytes.
    pub fn from_telegram_bytes(bytes: &[u8]) -> Self {
        Self::new(bytes.iter().copied())
    }

    /// Encode for Telegram `DocumentAttributeAudio.waveform`.
    pub fn to_telegram_bytes(&self) -> Vec<u8> {
        self.0
            .iter()
            .take(MAX_WAVEFORM_BARS)
            .map(|value| (*value).min(MAX_WAVEFORM_VALUE))
            .collect()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    pub fn bar_count(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Resample decoded peaks (linear 0.0..=1.0) into at most `max_bars`
    /// normalized 5-bit bars.  Silence yields a flat low line rather than an
    /// empty waveform so the bubble remains interactive.
    pub fn from_peaks(peaks: &[f32], max_bars: usize) -> Self {
        let bars = resample_peaks(peaks, max_bars.clamp(1, MAX_WAVEFORM_BARS));
        Self::new(bars)
    }

    /// Return normalized 0.0..=1.0 bar heights for rendering.  When the server
    /// sent no waveform, synthesize a deterministic low profile so the voice
    /// bubble keeps a stable layout.
    pub fn display_bars(&self, target_bars: usize) -> Vec<f32> {
        let target = target_bars.clamp(1, MAX_WAVEFORM_BARS);
        if self.0.is_empty() {
            return vec![0.18; target];
        }
        let source: Vec<f32> = self
            .0
            .iter()
            .map(|value| *value as f32 / MAX_WAVEFORM_VALUE as f32)
            .collect();
        let bars = resample_f32(&source, target);
        bars.into_iter()
            .map(|value| value.clamp(0.06, 1.0))
            .collect()
    }
}

fn resample_peaks(peaks: &[f32], bars: usize) -> Vec<u8> {
    if peaks.is_empty() {
        return vec![0; bars];
    }
    let max_peak = peaks
        .iter()
        .filter(|value| value.is_finite())
        .fold(0.0_f32, |acc, value| acc.max(value.abs()));
    if max_peak <= f32::EPSILON {
        return vec![0; bars];
    }
    let down = resample_f32(peaks, bars);
    down.into_iter()
        .map(|value| {
            let normalized = (value.abs() / max_peak).clamp(0.0, 1.0);
            (normalized * MAX_WAVEFORM_VALUE as f32).round() as u8
        })
        .collect()
}

fn resample_f32(source: &[f32], target: usize) -> Vec<f32> {
    if source.is_empty() {
        return vec![0.0; target];
    }
    if source.len() == target {
        return source.to_vec();
    }
    if source.len() > target {
        let mut out = Vec::with_capacity(target);
        for index in 0..target {
            let start = index * source.len() / target;
            let end = ((index + 1) * source.len() / target).max(start + 1);
            let peak = source[start..end.min(source.len())]
                .iter()
                .filter(|value| value.is_finite())
                .fold(0.0_f32, |acc, value| acc.max(value.abs()));
            out.push(peak);
        }
        return out;
    }
    // Upsample by nearest-window averaging so short recordings span the width.
    let mut out = Vec::with_capacity(target);
    for index in 0..target {
        let position = (index as f32 + 0.5) * source.len() as f32 / target as f32;
        let source_index = (position.floor() as usize).min(source.len() - 1);
        out.push(source[source_index].abs());
    }
    out
}

/// Convert raw little-endian signed 16-bit PCM to compressed peak buckets.
pub fn pcm_s16_le_peaks(bytes: &[u8], bucket_samples: usize) -> Vec<f32> {
    let bucket_samples = bucket_samples.max(1);
    let mut peaks = Vec::new();
    let mut peak = 0.0_f32;
    let mut count = 0usize;
    for chunk in bytes.as_chunks::<2>().0 {
        let sample = i16::from_le_bytes(*chunk);
        let normalized = (sample as f32 / 32768.0).abs();
        peak = peak.max(normalized);
        count += 1;
        if count == bucket_samples {
            peaks.push(peak);
            peak = 0.0;
            count = 0;
        }
    }
    if count > 0 {
        peaks.push(peak);
    }
    peaks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waveform_clamps_and_truncates_to_telegram_limits() {
        let values = [0u8, 5, 31, 99];
        let waveform = VoiceWaveform::new(values);
        assert_eq!(waveform.as_bytes(), &[0, 5, 31, 31]);

        let too_many = vec![7u8; 100];
        let waveform = VoiceWaveform::from_telegram_bytes(&too_many);
        assert_eq!(waveform.bar_count(), MAX_WAVEFORM_BARS);
        assert_eq!(waveform.to_telegram_bytes(), vec![7u8; MAX_WAVEFORM_BARS]);
    }

    #[test]
    fn waveform_from_peaks_normalizes_and_resamples() {
        let peaks = [0.0, 0.25, 0.5, 1.0];
        let waveform = VoiceWaveform::from_peaks(&peaks, 4);
        assert_eq!(waveform.as_bytes(), &[0, 8, 16, 31]);

        let short = VoiceWaveform::from_peaks(&[1.0], 12);
        assert_eq!(short.bar_count(), 12);
        assert!(short.as_bytes().iter().all(|value| *value == 31));

        let silence = VoiceWaveform::from_peaks(&[0.0, 0.0, 0.0], 5);
        assert_eq!(silence.as_bytes(), &[0, 0, 0, 0, 0]);
    }

    #[test]
    fn display_bars_fallback_and_pcm_peak_bucketing() {
        let empty = VoiceWaveform::default();
        assert_eq!(empty.display_bars(4), vec![0.18; 4]);

        let waveform = VoiceWaveform::new([0, 16, 31]);
        let bars = waveform.display_bars(3);
        assert_eq!(bars.len(), 3);
        assert!(bars[0] < bars[1] && bars[1] < bars[2]);

        let pcm: Vec<u8> = [0i16, 16384, -32768, 8192, 0]
            .into_iter()
            .flat_map(i16::to_le_bytes)
            .collect();
        let peaks = pcm_s16_le_peaks(&pcm, 2);
        assert_eq!(peaks.len(), 3);
        assert!((peaks[0] - 0.5).abs() < 0.001);
        assert_eq!(peaks[1], 1.0);
    }
}
