//! What the screen shows between "she said yes" and picking her up, one thing at a time:
//!
//! 1. her name in large letters at the top, for 4 seconds;
//! 2. right after it her text in the corner with the place she is at, and a prompt to mark it on the map;
//! 3. once marked, a line at the bottom for the whole way to her;
//! 4. when the player sits in a car, a tip on the left, for 4 seconds.
//!
//! This file only decides what is due; `bootycall.rs` shows it on the script thread.

/// How long step 1 stays; step 2 follows at once.
pub const ANNOUNCE_MS: u64 = 4_000;
pub const ANNOUNCE_SECS: f32 = ANNOUNCE_MS as f32 / 1000.0;
pub const TIP_SECS: f32 = 4.0;
/// Long enough to read an address.
pub const TEXT_SECS: f32 = 9.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Guide {
    /// 0: nothing to show.
    started_ms: u64,
    texted: bool,
    tip_shown: bool,
}

/// What the game looks like this moment.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    pub ms: u64,
    pub phone_open: bool,
    pub in_car: bool,
    /// Her place is on the map.
    pub marked: bool,
}

/// What is due this moment. `text` and `tip` are true once each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Due {
    pub text: bool,
    pub offer_mark: bool,
    pub line: bool,
    pub tip: bool,
}

impl Guide {
    pub const OFF: Self = Self { started_ms: 0, texted: false, tip_shown: false };

    pub fn start(now_ms: u64) -> Self {
        Self { started_ms: now_ms.max(1), ..Self::OFF }
    }

    pub fn is_on(&self) -> bool {
        self.started_ms != 0
    }

    pub fn step(&mut self, now: Now) -> Due {
        if !self.is_on() {
            return Due::default();
        }
        // The open phone covers the corner where the text appears, so the text waits for it.
        let text = !self.texted && !now.phone_open && now.ms.saturating_sub(self.started_ms) >= ANNOUNCE_MS;
        self.texted |= text;
        let tip = self.texted && now.marked && now.in_car && !self.tip_shown;
        self.tip_shown |= tip;
        Due { text, offer_mark: self.texted && !now.marked && !now.phone_open, line: self.texted && now.marked, tip }
    }
}

/// The place in the words of the one waiting there ("my place", not "her place").
pub fn in_own_words(area: &str) -> &str {
    match area {
        "her place in Key Lento" => "my place in Key Lento",
        "his houseboat on the bay" => "my houseboat on the bay",
        "Brian's Boatworks in Key Lento" => "my boatyard in Key Lento",
        "the spot where you met" => "the spot where we met",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Now {
        Now { ms, ..Now::default() }
    }

    #[test]
    fn steps_come_in_order_and_once() {
        let mut g = Guide::start(1_000);
        assert_eq!(g.step(at(1_000)), Due::default());
        assert_eq!(g.step(at(4_999)), Due::default());
        // The text comes the moment the large title is gone, together with the offer to mark the place.
        assert_eq!(g.step(at(5_000)), Due { text: true, offer_mark: true, ..Due::default() });
        assert_eq!(g.step(at(5_016)), Due { offer_mark: true, ..Due::default() });
        // Sitting in a car before marking shows nothing yet.
        assert_eq!(g.step(Now { in_car: true, ..at(6_000) }), Due { offer_mark: true, ..Due::default() });
        assert_eq!(g.step(Now { marked: true, ..at(7_000) }), Due { line: true, ..Due::default() });
        let driving = Now { marked: true, in_car: true, ..at(8_000) };
        assert_eq!(g.step(driving), Due { line: true, tip: true, ..Due::default() });
        assert_eq!(g.step(driving), Due { line: true, ..Due::default() });
    }

    #[test]
    fn an_open_phone_delays_the_text_and_hides_the_offer() {
        let mut g = Guide::start(1);
        assert_eq!(g.step(Now { phone_open: true, ..at(60_000) }), Due::default());
        assert!(g.step(at(60_100)).text);
        assert_eq!(g.step(Now { phone_open: true, ..at(60_200) }), Due::default());
    }

    #[test]
    fn nothing_without_a_date() {
        let mut g = Guide::OFF;
        assert_eq!(g.step(Now { marked: true, in_car: true, ..at(99_999) }), Due::default());
        // A date accepted in the very first millisecond still counts.
        assert!(Guide::start(0).is_on());
    }
}
