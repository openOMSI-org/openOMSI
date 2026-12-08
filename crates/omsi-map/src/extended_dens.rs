//! `extended_trafficdens.txt`: openOMSI's own traffic and passenger density curves by day of the
//! week and holiday status (#2206). OMSI 2 has one passenger curve for every day
//! (`global.cfg`) and road curves for Monday to Friday, Saturday and Sunday
//! (`unsched_trafficdens.txt`); this file gives a curve to each of the 16 days a map's
//! calendar tells apart: Monday to Sunday and public holidays, in school holidays or not.
//!
//! ```text
//! [group_road]            a random traffic group (its name in ailists.cfg), its scale
//! NormalCars
//! 1.0
//! [set_day_of_week]       the day: 1 Monday .. 7 Sunday, 8 public holiday;
//! 1                       then 0 outside school holidays, 1 in them
//! 0
//! [trafficdensity]        a point of the curve: the hour, the density
//! 0.000
//! 0.300
//! [group_passenger]       the passengers (`Standard`), the same way
//! Standard
//! 1.0
//! ```
//!
//! A day the file does not define, and a group it does not name, keep what OMSI 2's files
//! give them: a map that wants another Sunday only defines Sunday.

use omsi_cfg::CfgFile;
use std::path::Path;

/// The file, in the map's folder.
pub const FILE: &str = "extended_trafficdens.txt";

/// The day of `[set_day_of_week]` for a weekday (0 Monday .. 6 Sunday): 1 .. 7, or 8 on a
/// public holiday.
pub fn day_number(weekday: i32, public_holiday: bool) -> u8 {
    if public_holiday {
        8
    } else {
        weekday.rem_euclid(7) as u8 + 1
    }
}

/// A group's curves.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DensityGroup {
    pub name: String,
    /// Its scale (the group's line after the name).
    pub factor: f32,
    /// (day 1 ..= 8, in school holidays, the curve's (hour, density) points)
    pub days: Vec<(u8, bool, Vec<(f32, f32)>)>,
}

impl DensityGroup {
    /// The curve of `day` (see `day_number`) in or outside school holidays, when the file
    /// defines that day with at least one point.
    pub fn curve(&self, day: u8, school_holidays: bool) -> Option<&[(f32, f32)]> {
        self.days
            .iter()
            .find(|(d, h, c)| *d == day && *h == school_holidays && !c.is_empty())
            .map(|(.., c)| c.as_slice())
    }

    /// The density now: the scale times the day's curve at `hour`, when the day has one.
    pub fn density(&self, day: u8, school_holidays: bool, hour: f32) -> Option<f32> {
        self.curve(day, school_holidays)
            .map(|c| self.factor * crate::global::curve_at(c, hour).max(0.0))
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExtendedDensity {
    /// `[group_road]`: random traffic groups.
    pub road: Vec<DensityGroup>,
    /// `[group_passenger]`: the passengers (OMSI has one kind, `Standard`).
    pub passenger: Option<DensityGroup>,
}

impl ExtendedDensity {
    /// The map's file, or nothing (no file, or one without groups).
    pub fn load(map_dir: &Path) -> Option<ExtendedDensity> {
        let path = omsi_cfg::resolve_path(map_dir, FILE);
        let file = CfgFile::read(&path).ok()?;
        let d = Self::parse(&file);
        if d.road.is_empty() && d.passenger.is_none() {
            return None;
        }
        log::info!(
            "{FILE}: {} road groups{}",
            d.road.len(),
            if d.passenger.is_some() {
                ", passengers"
            } else {
                ""
            }
        );
        Some(d)
    }

    pub fn parse(f: &CfgFile) -> ExtendedDensity {
        let mut out = ExtendedDensity::default();
        // (which group the next days and points belong to: true the passengers')
        let mut current: Option<bool> = None;
        let mut r = f.reader();
        while let Some(k) = r.next_keyword() {
            match k.to_ascii_lowercase().as_str() {
                "group_road" | "group_passenger" => {
                    let g = DensityGroup {
                        name: r.str().trim().to_string(),
                        factor: r.f32(),
                        days: Vec::new(),
                    };
                    let passenger = k.eq_ignore_ascii_case("group_passenger");
                    if passenger {
                        out.passenger = Some(g);
                    } else {
                        out.road.push(g);
                    }
                    current = Some(passenger);
                }
                "set_day_of_week" => {
                    let (day, holidays) = (r.i32(), r.i32());
                    match out.group(current) {
                        Some(g) if (1..=8).contains(&day) => {
                            g.days.push((day as u8, holidays != 0, Vec::new()))
                        }
                        _ => log::warn!("{FILE}: a [set_day_of_week] {day} left out"),
                    }
                }
                "trafficdensity" => {
                    let (hour, density) = (r.f32(), r.f32());
                    if let Some((.., curve)) = out.group(current).and_then(|g| g.days.last_mut()) {
                        curve.push((hour, density));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The group being read: the passengers' (`Some(true)`) or the last road group's.
    fn group(&mut self, passenger: Option<bool>) -> Option<&mut DensityGroup> {
        match passenger? {
            true => self.passenger.as_mut(),
            false => self.road.last_mut(),
        }
    }

    /// The road group named `name` (as in ailists.cfg, regardless of case).
    pub fn road_group(&self, name: &str) -> Option<&DensityGroup> {
        self.road
            .iter()
            .find(|g| g.name.eq_ignore_ascii_case(name.trim()))
    }
}

#[cfg(test)]
#[path = "extended_dens_tests.rs"]
mod tests;
