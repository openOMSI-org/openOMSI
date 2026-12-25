//! The driver of a timetable bus working the stock MAN's ramp at the middle door: its script
//! lets the ramp out only with the driver's switches on (`door_handsteuerung`,
//! `cp_hub_mstr_sw`) and moves it in `ramplift_frame`, which its `{frame_ai}` does not run.

use super::engine_vars::Ev;
use super::*;

const SWITCHES: [&str; 2] = ["door_handsteuerung", "cp_hub_mstr_sw"];

/// The ramp of an AI vehicle as its driver works it.
#[derive(Default)]
pub struct StockRamp {
    /// A wheelchair user is to cross it.
    pub wanted: bool,
    /// Whether the vehicle's own frame moves the ramp (looked up once).
    moves_itself: Option<bool>,
}

impl VehicleInstance {
    /// Whether the ramp the driver put out is still out, or on its way.
    pub fn stock_ramp_out(&self) -> bool {
        self.stock_ramp.moves_itself.is_some() && self.var("ramp_pos").is_some_and(|x| x > 0.0)
    }

    /// The ramp out while it is wanted and the bus boards, and in again after; right after
    /// the scripts of an AI vehicle.
    pub fn work_stock_ramp(&mut self) {
        let wanted = self.stock_ramp.wanted && self.ev(Ev::AiAtStation).is_some_and(|v| v > 0.5);
        if !wanted && self.stock_ramp.moves_itself.is_none() {
            return;
        }
        let p = self.ty.program.clone();
        let (Some(block), Some(pos), true) = (
            p.macro_block("ramplift_frame"),
            p.var("ramp_pos"),
            p.trigger("ramplift_wunsch").is_some(),
        ) else {
            return;
        };
        let itself = *self.stock_ramp.moves_itself.get_or_insert_with(|| {
            let frame = if p.frame_ai.is_empty() {
                &p.frame
            } else {
                &p.frame_ai
            };
            frame.iter().any(|b| p.block_sets(*b, pos))
        });
        if wanted || self.var(SWITCHES[1]).is_some_and(|x| x > 0.5) {
            for name in SWITCHES {
                self.set_var(name, if wanted { 1.0 } else { 0.0 });
            }
        }
        if wanted && self.var("ramp_soll").is_some_and(|x| x < 0.5) {
            self.trigger("ramplift_wunsch");
        }
        if !itself && (wanted || self.stock_ramp_out()) {
            // (an AI vehicle's scripts measure no ground: the ramp fell through the kerb)
            self.update_ground_probe();
            self.vm
                .run_block(&p, block, &mut self.state, &mut self.host);
            self.host.ground_probe = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::timetable_run::tests::script_test_vehicle;

    const VARS: &str = "door_handsteuerung\ncp_hub_mstr_sw\nbremse_halte\ndoor_2\nramp_soll\nramp_pos\nramp_height\nAI_Scheduled_AtStation\n";
    /// Interlocked as the stock ramp is, and left out of the AI's frame as there.
    const SCRIPT: &str = "
{trigger:ramplift_wunsch}
    (L.L.bremse_halte) (L.L.door_handsteuerung) && (L.L.cp_hub_mstr_sw) &&
    {if}
        1 (S.L.ramp_soll)
    {endif}
{end}
{macro:ramplift_frame}
    (L.L.door_handsteuerung) ! (L.L.door_2) 0.1 < &&
    {if}
        0 (S.L.ramp_soll)
    {endif}
    (L.L.ramp_soll)
    {if}
        (L.L.ramp_pos) (L.S.Timegap) 0.15 * + 1 min (S.L.ramp_pos)
    {else}
        (L.L.ramp_pos) (L.S.Timegap) 0.15 * - 0 max (S.L.ramp_pos)
    {endif}
    2.024 -0.363 0.370 (M.V.GetHeightAbovePoint) (S.L.ramp_height)
{end}
{frame}
    (M.L.ramplift_frame)
{end}
{frame_ai}
    (L.L.AI_Scheduled_AtStation) 1 = (S.L.bremse_halte)
    (L.L.door_handsteuerung) (S.L.door_2)
{end}
";

    #[test]
    fn the_driver_of_a_timetable_bus_puts_the_stock_ramp_out_and_in() {
        let mut v = script_test_vehicle(SCRIPT, VARS, "");
        v.ground = Some(std::sync::Arc::new(|x, _| {
            Some(if x > 1.5 { 0.15 } else { 0.0 })
        }));
        let drive = |v: &mut crate::VehicleInstance, at_station: i32, wanted: bool, secs: usize| {
            for _ in 0..secs * 10 {
                v.stock_ramp.wanted = wanted;
                let frame = crate::vehicle::AiFrame {
                    at_station,
                    ..Default::default()
                };
                v.update_ai(0.1, &frame);
                v.work_stock_ramp();
            }
            v.var("ramp_pos").unwrap()
        };
        assert_eq!(drive(&mut v, 1, false, 5), 0.0, "nobody asks for it");
        assert!(drive(&mut v, 1, true, 10) > 0.995, "out for a wheelchair");
        assert!(v.stock_ramp_out());
        let height = v.var("ramp_height").unwrap();
        assert!((height - 0.22).abs() < 0.01, "on to the kerb: {height}");
        // (still wanted, and the bus shuts its doors to go)
        assert_eq!(drive(&mut v, -1, true, 10), 0.0, "in before it goes");
        assert_eq!(v.var("door_handsteuerung"), Some(0.0));
        assert_eq!(drive(&mut v, 0, true, 10), 0.0, "never on the road");
    }
}
