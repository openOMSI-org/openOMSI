//! What the others are told of a player on foot.

/// A player on foot: where, facing where, how fast, and whether sitting in some bus.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Walker {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    /// Where the body faces (degrees).
    pub heading: f32,
    pub speed: f32,
    /// Which way the walker goes (degrees): not where the body faces when stepping
    /// sideways or backwards (NaN from an older game: along `heading`).
    pub course: f32,
    pub seated: bool,
    /// Aboard a player's bus: that player's id, the place in its cabin (bus frame, m) and
    /// the seat taken (the others draw the walker in that bus, not at a world point that
    /// lags behind it).
    pub aboard: Option<Aboard>,
    /// Down on one knee, or bent low while walking.
    pub crouch: bool,
    /// How high they are off the ground in a jump (m; `z` has it in it).
    pub lift: f32,
}

/// Where a walker is in a player's bus.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Aboard {
    /// The bus's player (the host is 1).
    pub owner: u32,
    pub local: [f32; 3],
    pub seat: Option<u16>,
}
