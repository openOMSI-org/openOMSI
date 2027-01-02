use std::path::{Path, PathBuf};

use omsi_cfg::{CfgFile, CfgReader};

use crate::{season_phase::map_lat_lon_deg, weather_model::WeatherModel};

/// Monthly climate statistics per location, specified in the map's `openomsi_climate.cfg`
#[derive(Debug, Clone)]
pub struct ClimateStats {
    /// Mean temperatures (°C)
    pub temp: [f32; 12],
    /// Mean precipitations (mm)
    pub precip: [f32; 12],
}

impl ClimateStats {
    pub fn climate_file_path(map: &str, root: &Path) -> Option<PathBuf> {
        Path::new(map).parent().map(|dir| {
            let rel = dir.strip_prefix(root).unwrap_or(&dir);
            const CLIMATE_CFG: &'static str = "openomsi_climate.cfg";
            omsi_cfg::find_in_roots(&rel.join(CLIMATE_CFG).to_string_lossy())
                .map(|x| x.1)
                .unwrap_or_else(|| omsi_cfg::resolve_path(root, map).with_file_name(CLIMATE_CFG))
        })
    }

    /// Where the precipitation cache is read from (and written to): the first copy in
    /// the content roots, as `climate_file_path` finds `openomsi_climate.cfg`, else the
    /// map's own folder.
    pub fn cache_file_path(map: &str, root: &Path) -> Option<PathBuf> {
        Path::new(map).parent().map(|dir| {
            let rel = dir.strip_prefix(root).unwrap_or(&dir);
            const CLIMATE_CFG: &'static str = "openomsi_climate.cfg";
            const CLIMATE_CACHE_CFG: &'static str = "openomsi_climate_cache.cfg";
            omsi_cfg::find_in_roots(&rel.join(CLIMATE_CFG).to_string_lossy())
                .map(|x| x.1.parent().unwrap().join(CLIMATE_CACHE_CFG))
                .unwrap_or_else(|| {
                    omsi_cfg::resolve_path(root, map).with_file_name(CLIMATE_CACHE_CFG)
                })
        })
    }

    pub fn for_map(map: &str, root: &Path) -> Option<ClimateStats> {
        let climate_path = Self::climate_file_path(map, root)?;
        let f = CfgFile::read(climate_path).ok()?;
        Self::from_cfg(&f)
    }

    fn read_monthly_values(r: &mut CfgReader, what: &str) -> Option<Vec<f32>> {
        r.rest_of_block()
            .iter()
            .map(|x| x.trim())
            .filter(|x| !x.is_empty())
            .map(|x| x.parse::<f32>())
            .collect::<Result<Vec<f32>, _>>()
            .map_err(|e| log::warn!("{what} float parsing error: {e}"))
            .ok()
    }

    pub fn from_cfg(f: &CfgFile) -> Option<ClimateStats> {
        let mut r = f.reader();
        let mut temp: Option<Vec<f32>> = None;
        let mut precip: Option<Vec<f32>> = None;
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "temperature" => {
                    temp = Self::read_monthly_values(&mut r, "openomsi_climate.cfg: temperature");
                }
                "precipitation" => {
                    precip =
                        Self::read_monthly_values(&mut r, "openomsi_climate.cfg: precipitation");
                }
                _ => {
                    log::warn!("openomsi_climate.cfg: unknown section [{k}] occurred");
                }
            }
        }
        if let Some(t) = temp {
            let p = precip.unwrap_or_else(|| vec![0.0f32; 12]);
            if t.iter().all(|x| (-100.0..=100.0).contains(x))
                && p.iter().all(|x| (0.0..=5000.0).contains(x))
            {
                let t = t.as_array().or_else(|| { log::warn!("openomsi_climate.cfg: temperature: {} elements provided, 12 expected; falling back to default", t.len()); None })?;
                let p = p.as_array().or_else(||  { log::warn!("openomsi_climate.cfg: precipitation: {} elements provided, 12 expected; falling back to default", p.len()); None })?;
                Some(ClimateStats {
                    temp: *t,
                    precip: *p,
                })
            } else {
                log::warn!(
                    "openomsi_climate.cfg: some values non-finite or outside the range (-100 to 100 °C, 0 to 5000 mm)"
                );
                None
            }
        } else {
            log::warn!("openomsi_climate.cfg: incomplete configuration, falling back to default");
            None
        }
    }

    pub fn cache_for_map(map: &str, root: &Path) -> Option<[f32; 366]> {
        let climate_cfg_md = std::fs::metadata(Self::climate_file_path(map, root)?).ok()?;
        let timestamp = climate_cfg_md
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or(std::time::Duration::ZERO)
            .as_millis();
        let cache_path = Self::cache_file_path(map, root)?;
        let exists = std::fs::exists(&cache_path)
            .map_err(|e| {
                log::warn!(
                    "openomsi_climate_cache.cfg: cannot verify existence of {:?}: {e}",
                    cache_path
                )
            })
            .ok()?;
        if !exists {
            log::warn!(
                "openomsi_climate_cache.cfg: file {cache_path:?} does not exist, cache will be computed and written"
            );
            return None;
        }
        let f = CfgFile::read(cache_path).ok()?;
        let mut r = f.reader();
        let mut precip_cache = None;
        let mut timestamp_in_file = u128::MAX;
        let mut version_in_file = 0;
        let (mut lat_in_file, mut lon_in_file) = (0.0f32, 0.0f32);
        while let Some(k) = r.next_keyword() {
            match k.as_str() {
                "daily_precip" => {
                    precip_cache = Self::read_monthly_values(
                        &mut r,
                        "openomsi_climate_cache.cfg: precipitation cache",
                    );
                }
                "climate_cfg_timestamp" => {
                    timestamp_in_file = r.i64() as u128;
                }
                "map_location" => {
                    if let Some(coords) = Self::read_monthly_values(
                        &mut r,
                        "openomsi_climate_cache.cfg: map location",
                    ) {
                        let coords: Option<&[f32;2]> = coords.as_array().or_else(|| {log::warn!("openomsi_climate_cache.cfg: map_location expected 2 values, {} given", coords.len()); None });
                        if let Some(c) = coords {
                            lat_in_file = c[0];
                            lon_in_file = c[1];
                        } else {
                            return None;
                        }
                    } else {
                        log::warn!(
                            "openomsi_climate_cache.cfg: cache corrupted, wrong map_location section"
                        );
                    }
                }
                "model_version" => {
                    version_in_file = r.i64() as u64;
                }
                _ => {
                    log::warn!("openomsi_climate_cache.cfg: unknown section [{k}] occurred");
                }
            }
        }
        let (lat, lon) = map_lat_lon_deg(root, map);
        let same_place =
            (lat - lat_in_file as f64).abs() < 1e-4 && (lon - lon_in_file as f64).abs() < 1e-4;
        if !same_place
            || timestamp_in_file != timestamp
            || version_in_file != WeatherModel::MODEL_VERSION
        {
            if !same_place {
                log::warn!(
                    "openomsi_climate_cache.cfg: invalidating cache since it was taken for a different location: ({}, {}) != ({}, {})",
                    lat_in_file,
                    lon_in_file,
                    lat as f32,
                    lon as f32
                );
            }
            if timestamp_in_file != timestamp {
                log::warn!(
                    "openomsi_climate_cache.cfg: invalidating cache since it was taken for a different climate.cfg: {} != {}",
                    timestamp_in_file,
                    timestamp
                );
            }
            if version_in_file != WeatherModel::MODEL_VERSION {
                log::warn!(
                    "openomsi_climate_cache.cfg: invalidating cache since it was taken for a different weather model version: {} != {}",
                    version_in_file,
                    WeatherModel::MODEL_VERSION
                );
            }
            None
        } else if let Some(c) = precip_cache {
            if c.iter().all(|x| (0.0..=500.0).contains(x)) {
                let c: Option<&[f32; 366]> = c.as_array().or_else(|| {
                    log::warn!(
                        "openomsi_climate_cache.cfg: {} elements provided, 366 expected",
                        c.len()
                    );
                    None
                });
                c.map(|a| *a)
            } else {
                log::warn!(
                    "openomsi_climate_cache.cfg: some values non-finite or outside the range (0 to 500 mm per day)"
                );
                None
            }
        } else {
            log::warn!("openomsi_climate_cache.cfg: no cache found");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_climate_is_looked_for_beside_the_map_the_game_opens() {
        use super::ClimateStats;
        let root = std::env::temp_dir().join(format!("omsi-climate-{}", std::process::id()));
        let map = root.join("maps/Hill Town");
        std::fs::create_dir_all(&map).unwrap();
        std::fs::write(map.join("global.cfg"), "").unwrap();
        for name in [
            "maps/Hill Town/global.cfg",
            "//host/share/../../maps/Hill Town/global.cfg",
        ] {
            for found in [
                ClimateStats::climate_file_path(name, &root),
                ClimateStats::cache_file_path(name, &root),
            ] {
                assert!(found.as_ref().unwrap().starts_with(&map), "{found:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn custom_climate_is_read_properly() {
        use std::path::PathBuf;

        use omsi_cfg::CfgFile;

        use crate::climate::ClimateStats;

        let f1 = CfgFile {
            path: PathBuf::from("maps/test/openomsi_climate.cfg"),
            lines: [
                "[temperature]",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "9",
                "10",
                "11",
                "12",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect(),
        };
        let s1 = ClimateStats::from_cfg(&f1);
        assert!(s1.is_some());
        assert_eq!(
            s1.unwrap().temp,
            [
                1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0
            ]
        );

        let f2 = CfgFile {
            path: PathBuf::from("maps/test/openomsi_climate.cfg"),
            lines: [
                "[temperature]",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "",
                "7",
                "8",
                "9",
                "",
                "10",
                "11",
                "12",
                "",
                "",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect(),
        };
        let s2 = ClimateStats::from_cfg(&f2);
        assert!(s2.is_some());
        assert_eq!(
            s2.unwrap().temp,
            [
                1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0
            ]
        );

        let f3 = CfgFile {
            path: PathBuf::from("maps/test/openomsi_climate.cfg"),
            lines: [
                "[temperature]",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "",
                "[precipitation]",
                "25",
                "30",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect(),
        };
        let s3 = ClimateStats::from_cfg(&f3);
        assert!(s3.is_none());

        let f4 = CfgFile {
            path: PathBuf::from("maps/test/openomsi_climate.cfg"),
            lines: [
                "[temperatures]",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "9",
                "10",
                "11",
                "12",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect(),
        };
        let s4 = ClimateStats::from_cfg(&f4);
        assert!(s4.is_none());

        let f5 = CfgFile {
            path: PathBuf::from("maps/test/openomsi_climate.cfg"),
            lines: [
                "[temperature]",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "9",
                "10",
                "11",
                "NaN",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect(),
        };
        let s5 = ClimateStats::from_cfg(&f5);
        assert!(s5.is_none());

        let f6 = CfgFile {
            path: PathBuf::from("maps/test/openomsi_climate.cfg"),
            lines: [
                "[temperature]",
                "1",
                "2",
                "3",
                "4",
                "5",
                "6",
                "7",
                "8",
                "9",
                "10",
                "11",
                "-Inf",
            ]
            .iter()
            .map(|x| x.to_string())
            .collect(),
        };
        let s6 = ClimateStats::from_cfg(&f6);
        assert!(s6.is_none());
    }
}
