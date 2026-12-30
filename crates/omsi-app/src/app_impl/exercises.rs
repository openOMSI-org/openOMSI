//! Driving exercises (#5334): chosen in the pause menu, the bus put at their start, the mark
//! painted on the road, the result told and its best kept. What is judged how is
//! `omsi_sim::exercise`'s; map makers' own are text files in `Exercises`, of the content
//! folder or of the map.

use super::*;
use omsi_scene::plugin_meshes::{Mesh, MeshKey, PluginMeshes};
use omsi_sim::exercise::{self, Exercise, Kind, Outcome, Run};
use omsi_ui::i18n::tr_fill;
use omsi_ui::tr;
use std::path::PathBuf;

#[derive(Default)]
pub(crate) struct Exercises {
    /// The map they were read for, and its exercises.
    map: Option<PathBuf>,
    all: Vec<Exercise>,
    run: Option<Run>,
    /// The one driven last, for the key that starts it again.
    last: Option<Exercise>,
    paint: PluginMeshes,
    /// The mark on the road is to be painted anew (or taken away).
    repaint: bool,
}

fn best_file() -> Option<PathBuf> {
    omsi_cfg::folders::user_dir().map(|d| d.join("exercises.txt"))
}

fn best_text() -> String {
    let read = |f| std::fs::read_to_string(f).ok();
    best_file().and_then(read).unwrap_or_default()
}

fn name(e: &Exercise) -> String {
    let own = match e.kind {
        Kind::Stop => tr("Stop at the kerb"),
        Kind::Smooth => tr("Pull away and brake gently"),
        Kind::Corner => tr("Round a tight corner"),
        Kind::Bay => tr("Reverse into a bay"),
    };
    e.name.clone().unwrap_or_else(|| own.into_owned())
}

/// The map's exercises, each with its best result.
pub(crate) fn rows(app: &App) -> Vec<(String, String)> {
    let best = best_text();
    let all = app.menus.game_panels.exercises.all.iter().enumerate();
    all.map(|(i, e)| {
        let label = match exercise::best_in(&best, &e.id) {
            Some(b) => format!("{} - {b}/100", name(e)),
            None => name(e),
        };
        (label, format!("exercise {i}"))
    })
    .collect()
}

pub(crate) fn run(app: &mut App, arg: &str) {
    let i = arg.trim().parse::<usize>().ok();
    let chosen = i.and_then(|i| app.menus.game_panels.exercises.all.get(i).cloned());
    if let Some(e) = chosen {
        app.close_game_menu();
        app.start_exercise(e);
    }
}

fn told(e: &Exercise, o: &Outcome) -> String {
    let m = |x: f64| format!("{:.1}", x.abs());
    let (ahead, aside) = (m(o.ahead), m(o.aside));
    match e.kind {
        Kind::Stop => tr_fill(
            "{ahead} m from the mark, {aside} m from the kerb",
            &[("{ahead}", &ahead), ("{aside}", &aside)],
        ),
        Kind::Smooth => tr_fill(
            "Strongest jolt {jolt} m/s², {ahead} m from the mark",
            &[("{jolt}", &m(o.jolt as f64)), ("{ahead}", &ahead)],
        ),
        Kind::Corner => tr_fill(
            "{seconds} s, {hits} collisions",
            &[("{seconds}", &(o.seconds.round())), ("{hits}", &o.hits)],
        ),
        Kind::Bay => tr_fill(
            "{ahead} m from the end, {aside} m from the middle, {askew}° askew",
            &[
                ("{ahead}", &ahead),
                ("{aside}", &aside),
                ("{askew}", &m(o.askew)),
            ],
        ),
    }
}

impl App {
    fn start_exercise(&mut self, e: Exercise) {
        if !crate::admin::request_teleport(self, e.start.at.extend(0.0), e.start.heading) {
            return;
        }
        let Some(p) = self.player.as_ref() else {
            return;
        };
        self.service_msg = Some((format!("{}: {}", tr("Driving exercise"), name(&e)), 5.0));
        let state = &mut self.menus.game_panels.exercises;
        state.run = Some(Run::new(e.clone(), &p.vehicle));
        state.last = Some(e);
        state.repaint = true;
    }

    /// The exercise's key: the one driven last again from its start.
    pub(crate) fn exercise_again(&mut self) {
        let last = self.menus.game_panels.exercises.last.clone();
        if let Some(e) = last {
            self.start_exercise(e);
        }
    }

    /// The map has exercises to drive.
    pub(crate) fn has_exercises(&self) -> bool {
        self.player.as_ref().is_some_and(|p| !p.rail_bound)
            && !self.menus.game_panels.exercises.all.is_empty()
    }

    /// One frame of it: a new map's exercises are read, the one under way is judged.
    pub(crate) fn step_exercises(&mut self, dt: f32) {
        let state = &mut self.menus.game_panels.exercises;
        if let Some(world) = self.world.as_ref()
            && state.map.as_deref() != Some(world.map_dir.as_path())
        {
            let content = crate::startup::content_dir().unwrap_or_else(|| self.args.root.clone());
            let mut folders = vec![content.join("Exercises")];
            folders.extend(
                omsi_cfg::mirrored_dirs(&world.map_dir)
                    .into_iter()
                    .map(|d| d.join("Exercises")),
            );
            let map = world
                .map_dir
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            let mut seen = std::collections::HashSet::new();
            state.all = Exercise::of_map(&map, &folders)
                .into_iter()
                .filter(|e| seen.insert(e.id.clone()))
                .collect();
            state.map = Some(world.map_dir.clone());
            state.run = None;
            state.last = None;
        }
        let over = match (state.run.as_mut(), self.player.as_ref()) {
            (Some(run), Some(p)) if !self.clock.paused => run.step(&p.vehicle, dt),
            _ => None,
        };
        if let (Some(o), Some(run)) = (over, state.run.take_if(|_| over.is_some())) {
            let e = run.exercise;
            let before = best_text();
            if let (Some(text), Some(file)) =
                (exercise::with_best(&before, &e.id, o.points), best_file())
                && let Err(err) = std::fs::write(&file, text)
            {
                log::warn!("keeping the exercise's result: {err}");
            }
            let best = exercise::best_in(&before, &e.id).map_or(o.points, |b| b.max(o.points));
            let points = tr_fill(
                "{points} of 100 points (best: {best})",
                &[("{points}", &o.points), ("{best}", &best)],
            );
            log::info!("exercise {}: {o:?}", e.id);
            self.service_msg = Some((format!("{points}. {}", told(&e, &o)), 12.0));
        }
        self.paint_mark();
    }

    /// The mark's lines on the road, as long as its exercise is the one driven last.
    fn paint_mark(&mut self) {
        let state = &mut self.menus.game_panels.exercises;
        let (Some(r), Some(scene)) = (self.renderer.as_ref(), self.scene.as_mut()) else {
            return;
        };
        if state.last.is_none() && !state.repaint {
            return;
        }
        let repaint = std::mem::take(&mut state.repaint);
        let mut missing = false;
        let (last, world) = (&state.last, self.world.as_ref());
        let changes = |all: bool| -> Vec<(MeshKey, Option<Mesh>)> {
            if !all && !repaint {
                return Vec::new();
            }
            let lines = last.as_ref().map(exercise::painted).unwrap_or_default();
            let mut out = Vec::with_capacity(3);
            for i in 0..3 {
                let mesh = lines.get(i).and_then(|c| {
                    line(c, |p| {
                        let z = world.and_then(|w| w.walk_height(p.x, p.y));
                        missing |= z.is_none();
                        z
                    })
                });
                out.push(((0, format!("mark {i}")), mesh));
            }
            out
        };
        state.paint.sync(changes, None, r, scene);
        if missing {
            state.repaint = true;
        }
    }
}

/// One line of the mark just over the ground.
fn line(
    corners: &[glam::DVec2; 4],
    mut ground: impl FnMut(glam::DVec2) -> Option<f64>,
) -> Option<Mesh> {
    let at = corners[0].extend(ground(corners[0])?);
    let positions = corners.map(|c| {
        let z = ground(c).unwrap_or(at.z) + 0.03;
        (c.extend(z) - at).as_vec3().to_array()
    });
    Some(Mesh {
        positions: positions.to_vec(),
        normals: vec![[0.0, 0.0, 1.0]; 4],
        uvs: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        color: [1.0, 0.85, 0.1, 1.0],
        on_bus: false,
        origin: at.to_array(),
        rotation: [0.0; 3],
        two_sided: true,
        texture: None,
        glow: true,
    })
}
