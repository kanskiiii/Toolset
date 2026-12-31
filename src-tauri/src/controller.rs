//! What every lighting controller that only takes colours has in common.
use crate::effects::Rgb;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub about: String,
    /// How many can have their own colour.
    pub lights: usize,
}

impl Place {
    pub fn new(name: &str, about: &str, lights: usize) -> Self {
        Self { name: name.into(), about: about.into(), lights }
    }
}

/// The controller keeps the last colours it was sent, and nothing is saved to it.
pub trait Controller: Send {
    fn places(&self) -> Vec<Place>;
    fn show(&mut self, place: usize, colors: &[Rgb]) -> Result<(), String>;
    /// For the details a user can copy. A whole line, or nothing.
    fn about(&self) -> String {
        String::new()
    }
    /// Another program or Windows may have taken the lights since. Says again that the colours come from the app.
    fn claim(&mut self) {}
    /// Called after all places have their colours, for controllers that take them in one go.
    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// The colours over and over, as bytes, for more lights than there are colours.
pub fn repeat(colors: &[Rgb], lights: usize) -> Vec<u8> {
    colors.iter().cycle().take(lights).flatten().copied().collect()
}
