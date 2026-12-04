// SPDX-License-Identifier: GPL-3.0-or-later
//! The car menu's change of model: the newly chosen car fades in over one second while the one
//! shown fades out; then it is shown.

/// The fade's length, seconds (`0x10000` of the frame time's 16.16 seconds).
pub(crate) const FADE_SECONDS: f32 = 1.0;

/// The model shown and the one fading in.
pub(crate) struct CrossFade<T> {
    shown: Option<T>,
    incoming: Option<T>,
    /// Seconds into the fade.
    elapsed: f32,
}

impl<T> CrossFade<T> {
    pub(crate) fn new() -> Self {
        Self {
            shown: None,
            incoming: None,
            elapsed: 0.0,
        }
    }

    /// The model chosen last: the one fading in, or else the one shown.
    pub(crate) fn newest(&self) -> Option<&T> {
        self.incoming.as_ref().or(self.shown.as_ref())
    }

    /// A new car: fades in over the one shown, or replaces the one fading in and starts the fade
    /// again. The first is shown at once.
    pub(crate) fn change(&mut self, model: T) {
        if self.shown.is_none() {
            self.shown = Some(model);
            return;
        }
        self.incoming = Some(model);
        self.elapsed = 0.0;
    }

    /// The same car in another look (style, finish): replaces the newest, keeping the fade.
    pub(crate) fn restyle(&mut self, model: T) {
        match &mut self.incoming {
            Some(incoming) => *incoming = model,
            None => self.shown = Some(model),
        }
    }

    /// The incoming model's opacity, 0 to 255.
    pub(crate) fn alpha(&self) -> u8 {
        // Truncated as the game stores it: 0 ≤ elapsed ≤ FADE_SECONDS while fading.
        (self.elapsed / FADE_SECONDS * f32::from(u8::MAX)) as u8
    }

    /// Moves the fade on by a frame's `seconds`, after it is drawn; past its end the incoming model
    /// becomes the one shown.
    pub(crate) fn advance(&mut self, seconds: f32) {
        if self.incoming.is_none() {
            return;
        }
        self.elapsed += seconds;
        if self.elapsed > FADE_SECONDS {
            self.shown = self.incoming.take();
            self.elapsed = 0.0;
        }
    }

    /// The model shown and, while fading, the one fading in.
    pub(crate) fn models_mut(&mut self) -> (Option<&mut T>, Option<&mut T>) {
        (self.shown.as_mut(), self.incoming.as_mut())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 60.0;

    #[test]
    fn the_first_car_is_shown_at_once() {
        let mut fade = CrossFade::new();
        fade.change("AV1");
        assert_eq!(fade.models_mut(), (Some(&mut "AV1"), None));
    }

    #[test]
    fn a_new_car_fades_in_over_a_second() {
        let mut fade = CrossFade::new();
        fade.change("AV1");
        fade.change("DOPPLE");
        assert_eq!(fade.alpha(), 0);
        assert_eq!(fade.newest(), Some(&"DOPPLE"));

        fade.advance(FADE_SECONDS / 2.0);
        assert_eq!(fade.alpha(), 127);
        assert_eq!(fade.models_mut(), (Some(&mut "AV1"), Some(&mut "DOPPLE")));

        fade.advance(FADE_SECONDS / 2.0);
        assert_eq!(fade.alpha(), 255);
        fade.advance(FRAME);
        assert_eq!(fade.models_mut(), (Some(&mut "DOPPLE"), None));
    }

    #[test]
    fn a_change_while_fading_replaces_the_incoming_car_and_starts_again() {
        let mut fade = CrossFade::new();
        fade.change("AV1");
        fade.change("DOPPLE");
        fade.advance(0.6);
        fade.change("BAKAR");
        assert_eq!(fade.alpha(), 0);
        assert_eq!(fade.models_mut(), (Some(&mut "AV1"), Some(&mut "BAKAR")));
    }

    #[test]
    fn a_restyle_replaces_the_newest_without_a_fade() {
        let mut fade = CrossFade::new();
        fade.change("AV1");
        fade.restyle("AV1 chrome");
        assert_eq!(fade.models_mut(), (Some(&mut "AV1 chrome"), None));

        fade.change("DOPPLE");
        fade.advance(0.5);
        fade.restyle("DOPPLE chrome");
        assert_eq!(fade.alpha(), 127);
        assert_eq!(fade.newest(), Some(&"DOPPLE chrome"));
    }
}
