//! The note lengths a synced delay time can be, and the host tempo they're measured against
//! (ADR 0004).

use nice_plug::prelude::Enum;

/// A note length. A bar is four beats, a bar of 4/4. Dotted notes are 1.5 times as long,
/// triplets two thirds. The `#[id]`s are saved by hosts, so never rename them.
#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Division {
    #[id = "1bar"]
    #[name = "1 bar"]
    Bar1,
    #[id = "2d"]
    #[name = "1/2 dotted"]
    HalfDotted,
    #[id = "2"]
    #[name = "1/2"]
    Half,
    #[id = "2t"]
    #[name = "1/2 triplet"]
    HalfTriplet,
    #[id = "4d"]
    #[name = "1/4 dotted"]
    QuarterDotted,
    #[id = "4"]
    #[name = "1/4"]
    Quarter,
    #[id = "4t"]
    #[name = "1/4 triplet"]
    QuarterTriplet,
    #[id = "8d"]
    #[name = "1/8 dotted"]
    EighthDotted,
    #[id = "8"]
    #[name = "1/8"]
    Eighth,
    #[id = "8t"]
    #[name = "1/8 triplet"]
    EighthTriplet,
    #[id = "16d"]
    #[name = "1/16 dotted"]
    SixteenthDotted,
    #[id = "16"]
    #[name = "1/16"]
    Sixteenth,
    #[id = "16t"]
    #[name = "1/16 triplet"]
    SixteenthTriplet,
    #[id = "32d"]
    #[name = "1/32 dotted"]
    ThirtySecondDotted,
    #[id = "32"]
    #[name = "1/32"]
    ThirtySecond,
    #[id = "32t"]
    #[name = "1/32 triplet"]
    ThirtySecondTriplet,
}

impl Division {
    /// The length in beats (quarter notes).
    pub fn beats(self) -> f64 {
        use Division::*;
        let (note, factor) = match self {
            Bar1 => (4.0, 1.0),
            HalfDotted => (2.0, 1.5),
            Half => (2.0, 1.0),
            HalfTriplet => (2.0, 2.0 / 3.0),
            QuarterDotted => (1.0, 1.5),
            Quarter => (1.0, 1.0),
            QuarterTriplet => (1.0, 2.0 / 3.0),
            EighthDotted => (0.5, 1.5),
            Eighth => (0.5, 1.0),
            EighthTriplet => (0.5, 2.0 / 3.0),
            SixteenthDotted => (0.25, 1.5),
            Sixteenth => (0.25, 1.0),
            SixteenthTriplet => (0.25, 2.0 / 3.0),
            ThirtySecondDotted => (0.125, 1.5),
            ThirtySecond => (0.125, 1.0),
            ThirtySecondTriplet => (0.125, 2.0 / 3.0),
        };
        note * factor
    }

    /// The length in ms at a tempo in beats per minute.
    pub fn ms(self, tempo: f64) -> f64 {
        self.beats() * 60_000.0 / tempo
    }
}

/// The tempo to use when the host doesn't give one.
pub const DEFAULT_TEMPO: f64 = 120.0;

/// The host's tempo, or 120 BPM when it gives none (or nonsense).
pub fn tempo_or_default(tempo: Option<f64>) -> f64 {
    tempo.filter(|t| t.is_finite() && *t > 0.0).unwrap_or(DEFAULT_TEMPO)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn note_lengths_in_ms() {
        assert!(close(Division::Quarter.ms(120.0), 500.0));
        assert!(close(Division::Bar1.ms(120.0), 2_000.0));
        assert!(close(Division::EighthDotted.ms(120.0), 375.0));
        assert!(close(Division::EighthTriplet.ms(120.0), 500.0 / 3.0));
        assert!(close(Division::Sixteenth.ms(90.0), 60_000.0 / 90.0 / 4.0));
    }

    #[test]
    fn each_note_is_dotted_then_straight_then_triplet() {
        use Division::*;
        let groups = [
            [HalfDotted, Half, HalfTriplet],
            [QuarterDotted, Quarter, QuarterTriplet],
            [EighthDotted, Eighth, EighthTriplet],
            [SixteenthDotted, Sixteenth, SixteenthTriplet],
            [ThirtySecondDotted, ThirtySecond, ThirtySecondTriplet],
        ];
        for group in groups {
            assert!(close(group[0].beats(), group[1].beats() * 1.5));
            assert!(close(group[2].beats(), group[1].beats() * 2.0 / 3.0));
        }
        // The bar is the longest, the 1/32 triplet the shortest.
        for i in 1..Division::variants().len() - 1 {
            let beats = Division::from_index(i).beats();
            assert!(beats < Bar1.beats() && beats > ThirtySecondTriplet.beats());
        }
    }

    #[test]
    fn missing_tempo_falls_back_to_120() {
        assert_eq!(tempo_or_default(None), DEFAULT_TEMPO);
        assert_eq!(tempo_or_default(Some(0.0)), DEFAULT_TEMPO);
        assert_eq!(tempo_or_default(Some(f64::NAN)), DEFAULT_TEMPO);
        assert_eq!(tempo_or_default(Some(140.0)), 140.0);
    }
}
