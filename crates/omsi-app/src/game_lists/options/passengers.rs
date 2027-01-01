use super::*;

/// The passengers' switches the simulation keeps a copy of: whom they signal to, and what
/// they go by when they board.
pub(super) fn toggle_set_passengers(
    app: &mut App,
    id: &str,
    on: bool,
    bit: String,
) -> Option<(&'static str, String)> {
    match id {
        "passenger_hailing" => {
            app.settings.passenger_hailing = on;
            if let Some(h) = app.session.humans.as_mut() {
                h.visual_hailing = on;
            }
            Some(("passenger_hailing", bit))
        }
        "passenger_hailing_requests" => {
            app.settings.passenger_hailing_requests = on;
            (app.session.humans.iter_mut()).for_each(|h| h.hail_requests_only = on);
            Some(("passenger_hailing_requests", bit))
        }
        "pax_need_sign" => {
            app.settings.pax_need_sign = on;
            (app.session.humans.iter_mut()).for_each(|h| h.sign_only = on);
            Some(("pax_need_sign", bit))
        }
        "announce_universal" => {
            app.settings.announce_universal = on;
            Some(("announce_universal", bit))
        }
        "pax_ask_early" => {
            app.settings.pax_ask_early = on;
            (app.session.humans.iter_mut()).for_each(|h| h.ask_early = on);
            Some(("pax_ask_early", bit))
        }
        "cash_till" => {
            app.settings.cash_till = on;
            (app.session.humans.iter_mut()).for_each(|h| h.cash_till = on);
            Some(("cash_till", bit))
        }
        "pax_sway" => {
            app.settings.pax_sway = on;
            // (the natural animations have their own)
            let own = app.settings.passenger_animation == "enhanced";
            (app.session.humans.iter_mut()).for_each(|h| h.sway.on = on && !own);
            Some(("pax_sway", bit))
        }
        "pax_events" => {
            app.settings.pax_events = on;
            (app.session.humans.iter_mut()).for_each(|h| h.events.on = on);
            Some(("pax_events", bit))
        }
        "pax_lost_property" => {
            app.settings.pax_lost_property = on;
            (app.session.humans.iter_mut()).for_each(|h| {
                h.lost.on = on;
                if !on {
                    h.lost.clear();
                }
            });
            Some(("pax_lost_property", bit))
        }
        "pax_loud" => {
            app.settings.pax_loud = on;
            (app.session.humans.iter_mut()).for_each(|h| h.loud.on = on);
            Some(("pax_loud", bit))
        }
        "pax_school" => {
            app.settings.pax_school = on;
            (app.session.humans.iter_mut()).for_each(|h| h.school.on = on);
            Some(("pax_school", bit))
        }
        "pax_questions" => {
            app.settings.pax_questions = on;
            (app.session.humans.iter_mut()).for_each(|h| h.questions.on = on);
            Some(("pax_questions", bit))
        }
        "pax_dynamic_demand" => {
            app.settings.pax_dynamic_demand = on;
            (app.session.humans.iter_mut()).for_each(|h| h.demand.set_enabled(on));
            Some(("pax_dynamic_demand", bit))
        }
        "pax_make_way" => {
            app.settings.pax_make_way = on;
            (app.session.humans.iter_mut()).for_each(|h| h.aisle_room = on);
            Some(("pax_make_way", bit))
        }
        "pax_ride_back" => {
            app.settings.pax_ride_back = on;
            (app.session.humans.iter_mut()).for_each(|h| h.ride_back = on);
            Some(("pax_ride_back", bit))
        }
        _ => None,
    }
}
