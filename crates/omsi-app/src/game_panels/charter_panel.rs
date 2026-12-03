//! A charter trip's summary when the last of the group is off: where from and to, the
//! departure, the time to arrive by and the arrival, the distance, how smoothly it was
//! driven and the fare.

use super::{button, card, divider, el, grow_row, note, row, text, theme_color, title};
use crate::charter::{Summary, clock_text};
use omsi_plugin::ui::{Anchor, Element, Kind, Panel, Rgba, RowAlign, Weight};
use omsi_ui::theme::Palette;
use omsi_ui::tr;

fn icon(name: &str, size: f32, color: Rgba) -> Element {
    Element {
        color: Some(color),
        ..el(
            None,
            Kind::Icon {
                name: name.to_string(),
                size,
            },
        )
    }
}

fn label(t: &str, pal: Palette) -> Element {
    Element {
        color: Some(theme_color(pal.text_dim)),
        ..text(&tr(t), 12.0, Weight::Medium)
    }
}

pub(crate) struct CharterPanel {
    summary: Summary,
}

impl CharterPanel {
    pub(crate) fn new(summary: Summary) -> CharterPanel {
        CharterPanel { summary }
    }

    pub(crate) fn panel(&self, pal: Palette) -> Panel {
        let s = &self.summary;
        let accent = theme_color(pal.accent);
        let lit = s.stars();
        let stars = el(
            None,
            Kind::Row {
                children: (0..5)
                    .map(|k| {
                        icon(
                            "star",
                            18.0,
                            if k < lit {
                                accent
                            } else {
                                theme_color(pal.text_faint)
                            },
                        )
                    })
                    .collect(),
                gap: 2.0,
                align: RowAlign::End,
            },
        );
        let mut children = vec![
            row(
                vec![
                    icon("directions_bus", 22.0, accent),
                    Element {
                        grow: true,
                        ..title(&tr("Charter trip complete"))
                    },
                    stars,
                ],
                RowAlign::Start,
            ),
            text(&format!("{}  →  {}", s.from, s.to), 14.0, Weight::Medium),
        ];
        if s.elsewhere {
            children.push(Element {
                color: Some(theme_color(pal.warn)),
                ..text(
                    &tr("The group got off before the destination."),
                    13.0,
                    Weight::Medium,
                )
            });
        }
        children.push(divider());
        let arrival = match s.late_min() {
            Some(m) if m > 0.5 => format!("{} ({:+.0} min)", clock_text(s.arrive), m),
            Some(m) if m < -0.5 => format!("{} ({:+.0} min)", clock_text(s.arrive), m),
            Some(_) => format!("{} ({})", clock_text(s.arrive), tr("on time")),
            None => clock_text(s.arrive),
        };
        let tiles = [
            ("groups", format!("{} / {}", s.carried, s.booked), "passengers"),
            ("route", format!("{:.1} km", s.km), "distance"),
            ("payments", format!("{:.0}", s.fare), "fare"),
        ];
        let times = [
            ("departure_board", clock_text(s.depart), "departure"),
            (
                "schedule",
                s.due.map(clock_text).unwrap_or_else(|| "-".into()),
                "arrive by",
            ),
            ("flag", arrival, "arrival"),
        ];
        for set in [&tiles, &times] {
            children.push(grow_row(
                set.iter()
                    .map(|(i, v, _)| {
                        row(
                            vec![icon(i, 18.0, accent), text(v, 16.0, Weight::Bold)],
                            RowAlign::Start,
                        )
                    })
                    .collect(),
            ));
            children.push(grow_row(set.iter().map(|(_, _, l)| label(l, pal)).collect()));
        }
        children.push(divider());
        let grade = if s.comfort >= 80 {
            pal.ok
        } else if s.comfort >= 50 {
            pal.warn
        } else {
            pal.danger
        };
        children.push(row(
            vec![
                icon("airline_seat_recline_normal", 16.0, accent),
                Element {
                    grow: true,
                    ..label("comfort", pal)
                },
                Element {
                    color: Some(theme_color(grade)),
                    ..text(&format!("{} %", s.comfort), 13.0, Weight::Bold)
                },
            ],
            RowAlign::Start,
        ));
        children.push(Element {
            color: Some(theme_color(grade)),
            ..el(
                None,
                Kind::Bar {
                    value: (s.comfort as f32 / 100.0).clamp(0.0, 1.0),
                    height: 6.0,
                    background: None,
                    segments: Vec::new(),
                },
            )
        });
        children.push(note(
            &format!(
                "{}: {}    {}: {}",
                tr("harsh braking"),
                s.harsh_brakes,
                tr("sharp bends"),
                s.harsh_bends
            ),
            pal,
        ));
        children.push(grow_row(vec![button(
            "close",
            &tr("Close"),
            Some("close"),
        )]));
        card(Anchor::Center, 0.0, 0.0, 520.0, 236, pal, children)
    }
}

pub(crate) fn click(app: &mut crate::App, el: &str) {
    if el == "close" {
        app.menus.game_panels.charter = None;
    }
}
