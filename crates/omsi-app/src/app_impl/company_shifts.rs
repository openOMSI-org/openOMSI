//! The game menu's page of the shifts the player has in their companies (`omsi_shared_company`).

use super::*;
use crate::game_lists::ListKind;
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
    let clock = crate::units::ClockFormat::now();
    let page = &app.menus.game_panels.company.shifts;
    page.rows(&app.args.map, tr_fill, |s| clock.time(s, false))
}

pub(crate) fn run(app: &mut App, arg: &str) {
    app.save_session();
    app.menus.game_panels.company.shifts.run(arg);
}

impl App {
    pub(crate) fn has_company_shifts(&self) -> bool {
        let member = &self.menus.game_panels.company.member;
        self.player.is_some() && *member.get_or_init(game::is_member)
    }

    pub(crate) fn open_company_shifts(&mut self) {
        self.save_session();
        self.menus.game_panels.company.shifts.look();
        self.open_list(ListKind::CompanyShifts);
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
            News::Drive(d) => {
                self.close_game_menu();
                self.set_clock_for(&d);
                self.menus.game_panels.company.next = Some((d, DATE_SETTLES));
            }
            News::Paid(pay) => {
                crate::game_lists::end_duty(self);
                let text = tr_fill(
                    "The company paid you {pay}",
                    &[("{pay}", &format!("{pay} €"))],
                );
                self.service_msg = Some((text, 6.0));
            }
        }
        if self.menus.list_kind == Some(ListKind::CompanyShifts) {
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
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn the_clock_is_set_five_minutes_before_the_trip_on_its_day() {
        let args = Args::parse_from(["openomsi"]);
        let mut app = crate::assemble_app(args, Default::default());
        app.settings.time_sync = false;
        app.clock.set_date(2006, 12, 30);
        app.clock.time = 50_000.0;
        let mut d = Drive {
            line: "12".into(),
            tour: "1".into(),
            trip: 0,
            leaves: 36_000.0,
            date: "2006-12-31".into(),
        };
        app.set_clock_for(&d);
        assert_eq!(
            (app.clock.day_month(), app.clock.time),
            ((31, 12), 35_700.0)
        );
        d.leaves = 87_000.0;
        app.set_clock_for(&d);
        assert_eq!(
            (app.clock.year, app.clock.time),
            (2007, 300.0),
            "past midnight"
        );
    }
}
