//! The game menu's page of the shifts the player has in their companies (`omsi_shared_company`).

use super::*;
use crate::game_lists::{ListKind, button, row};
use crate::units::ClockFormat;
use omsi_shared_company::game::{self, Drive, News, Shifts};
use omsi_ui::i18n::tr_fill;

/// A new date reaches the timetable some frames after the clock.
const DATE_SETTLES: f32 = 1.0;

#[derive(Default)]
pub(crate) struct CompanyShifts {
    shifts: Shifts,
    member: std::sync::OnceLock<bool>,
    next: Option<(Drive, f32)>,
}

pub(crate) fn rows(app: &App) -> Vec<(String, String)> {
    let clock = ClockFormat::now();
    let page = &app.menus.game_panels.company.shifts;
    let rows = page.rows(&app.args.map, tr_fill, |s| clock.time(s, false));
    rows.into_iter()
        .map(|r| match r.button {
            Some((text, action)) => button(&r.name, &text, &r.detail, &action),
            None => (row(&r.name, 'i', "", &r.detail, None), String::new()),
        })
        .collect()
}

pub(crate) fn run(app: &mut App, arg: &str) {
    app.save_session();
    // (the end of a shift tells the company how its bus comes back)
    app.record_depot_bus();
    let shifts = &mut app.menus.game_panels.company.shifts;
    shifts.run(arg, &app.args.map, app.clock.time);
}

impl App {
    pub(crate) fn has_company_shifts(&self) -> bool {
        let member = &self.menus.game_panels.company.member;
        (self.player.is_some() || self.args.map == omsi_launcher_lib::DEPOT_MAP)
            && *member.get_or_init(game::is_member)
    }

    pub(crate) fn open_company_shifts(&mut self) {
        self.save_session();
        let shifts = &mut self.menus.game_panels.company.shifts;
        shifts.look(&self.args.map);
        self.open_list(ListKind::CompanyShifts);
    }

    /// The board a depot has on its wall.
    pub(crate) fn open_shift_board(&mut self) {
        if *(self.menus.game_panels.company.member).get_or_init(game::is_member) {
            self.open_game_menu();
            return self.open_company_shifts();
        }
        let text = match self.args.next_shift() {
            Some(shift) => crate::depot_visit::shift_text(&shift),
            None => game::career_shift(tr_fill, |s| ClockFormat::now().time(s, false))
                .unwrap_or_else(|| tr_fill("Nothing planned.", &[])),
        };
        self.service_msg = Some((text, 10.0));
    }

    pub(crate) fn step_company_shifts(&mut self, dt: f32) {
        let state = &mut self.menus.game_panels.company;
        if let Some((_, wait)) = state.next.as_mut() {
            *wait -= dt;
        }
        if let Some((d, _)) = state.next.take_if(|(_, wait)| *wait <= 0.0) {
            crate::game_lists::start_duty_at(self, &d.line, &d.tour, d.trip, 0);
        }
        let Some(news) = self.menus.game_panels.company.shifts.news() else {
            return;
        };
        match news {
            News::Look => {}
            News::Drive(Drive { shift: Some(s), .. }) => {
                self.close_list();
                self.close_game_menu();
                // (the bus comes to its bay, and what to do is told)
                (self.args.shift, self.session.depot_ids.to_park) = (Some(s), None);
            }
            News::Drive(d) => {
                self.close_list();
                self.close_game_menu();
                self.set_clock_for(&d);
                if !d.bus.is_empty() && self.args.depot.as_deref() != Some(&d.bus) {
                    self.take_depot_bus(&d.bus, true);
                }
                self.menus.game_panels.company.next = Some((d, DATE_SETTLES));
            }
            News::Ended { line, tour } => {
                self.args.shift = None;
                let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
                let duty = self.session.duty.as_ref();
                if duty.is_some_and(|d| same(&d.line, &line) && same(&d.tour, &tour)) {
                    crate::game_lists::end_duty(self);
                }
            }
        }
        if self.menus.game_menu.is_some() && self.menus.list_kind == Some(ListKind::CompanyShifts) {
            self.refresh_list();
        }
    }

    /// Five minutes before the trip leaves, unless the clock is shared or the real one.
    fn set_clock_for(&mut self, d: &Drive) {
        if self.net.lan.is_some() || self.real_time_locked() {
            return;
        }
        let days = clock::calendar_date_shift(&self.clock, &d.date).unwrap_or(0.0);
        self.shift_clock(days + (d.leaves - 300.0).max(0.0) - self.clock.time);
    }
}

#[cfg(test)]
#[path = "company_shifts_tests.rs"]
mod tests;
