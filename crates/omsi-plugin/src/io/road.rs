//! What a plugin reads of the lanes and the lights on them.

/// Where a rail vehicle is on its track, along the track rather than in x and y (#3969).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackPos {
    /// An index into the map's lanes.
    pub lane: usize,
    pub s: f32,
    pub lane_length: f32,
    pub forward: bool,
    /// Net metres along the tracks since it was put on them: backing up takes them off,
    /// below zero too.
    pub travelled: f64,
}

/// The street lane the player's bus drives along.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BusLane {
    /// An index into the map's lanes.
    pub lane: usize,
    pub s: f32,
    pub lane_length: f32,
    pub speed_limit_kmh: f32,
    /// A path of a junction (of a scenery object), not of a road.
    pub junction: bool,
    /// The way its drivers indicate: 0 none, 1 left, 2 right.
    pub turn: u8,
    pub stop_sign: bool,
    pub has_light: bool,
}

/// A traffic light ahead.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Light {
    /// "red", "red_yellow", "green", "green_yellow", "yellow", "dark".
    pub aspect: &'static str,
    /// Seconds to its next change.
    pub change_in: f32,
    /// Metres from the bus to it.
    pub distance: f64,
}

/// The lane the bus is on, where a traffic light stands at its start.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EnteredLight {
    pub lane: usize,
    pub red: bool,
    /// Far enough along the lane to tell it from the others that start at the same line.
    pub clear: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Lane {
    pub index: usize,
    pub distance: f64,
    pub speed_limit_kmh: f32,
    pub name: String,
    pub has_light: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedCameraSpec {
    pub kind: String,
    pub label: String,
    pub pos: [f64; 3],
    pub heading_deg: Option<f64>,
    pub radius: f32,
    pub speed_limit_kmh: Option<f32>,
    pub tolerance_kmh: Option<f32>,
    pub bidirectional: bool,
    pub flash_color: [f32; 3],
    pub flash_pos: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedCameraInfo {
    pub id: u64,
    pub kind: String,
    pub label: String,
    pub pos: [f64; 3],
    pub flash_pos: [f64; 3],
    pub radius: f32,
    pub speed_limit_kmh: Option<f32>,
    pub tolerance_kmh: Option<f32>,
    pub bidirectional: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpeedCameraTrigger {
    pub camera_id: Option<u64>,
    pub kind: String,
    pub label: String,
    pub pos: [f64; 3],
    pub color: [f32; 3],
    pub speed_kmh: f32,
    pub limit_kmh: f32,
    pub is_player: bool,
    pub vehicle_id: u64,
    pub count_fine: bool,
}
