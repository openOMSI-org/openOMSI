use crate::App;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub(crate) const ACTION: &str = "sel audio_output";
const UNAVAILABLE: &str = "Saved output unavailable";

type Outputs = Vec<(String, String)>;

#[derive(Default)]
pub(crate) struct AudioOutputs {
    devices: Outputs,
    fetched: Option<Instant>,
    pending: Option<Receiver<Outputs>>,
}

impl AudioOutputs {
    pub(crate) fn request(&mut self) {
        if self.pending.is_some()
            || self
                .fetched
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
        {
            return;
        }
        let (send, receive) = mpsc::channel();
        if std::thread::Builder::new()
            .name("audio output list".into())
            .spawn(move || {
                let _ = send.send(omsi_audio::mixer::output_devices());
            })
            .is_ok()
        {
            self.pending = Some(receive);
        }
    }

    fn update(&mut self) -> bool {
        match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(devices)) => {
                self.devices = devices;
                self.fetched = Some(Instant::now());
                self.pending = None;
                true
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.pending = None;
                false
            }
            _ => false,
        }
    }
}

pub(crate) fn row_index(app: &App) -> Option<usize> {
    app.menus
        .admin_list
        .as_ref()?
        .iter()
        .position(|(_, action)| action == ACTION)
}

pub(crate) fn poll(app: &mut App) {
    if !app.menus.settings_cache.audio_outputs.update() {
        return;
    }
    if let Some(at) = row_index(app) {
        let updated = row(app);
        if let Some(items) = app.menus.admin_list.as_mut() {
            items[at] = updated;
        }
        if app.menus.dropdown.as_ref().is_some_and(|d| d.row == at) {
            app.menus.dropdown = super::dropdown_for(app, at, ACTION);
            app.dd_reveal();
        }
    }
}

pub(super) fn row(app: &App) -> (String, String) {
    let selected = &app.settings.audio_output;
    let outputs = &app.menus.settings_cache.audio_outputs;
    let label = if selected.is_empty() {
        "System default"
    } else {
        outputs
            .devices
            .iter()
            .find(|(id, _)| id == selected)
            .map_or(
                if outputs.fetched.is_some() {
                    UNAVAILABLE
                } else {
                    ""
                },
                |(_, name)| name,
            )
    };
    (
        super::row(
            "Audio output",
            'o',
            label,
            "Where the game plays its sound",
            None,
        ),
        ACTION.into(),
    )
}

pub(super) fn choices(app: &App) -> (Outputs, Option<usize>) {
    use omsi_ui::tr;
    let selected = &app.settings.audio_output;
    let outputs = &app.menus.settings_cache.audio_outputs;
    let mut items = vec![(
        tr("System default").into_owned(),
        "pick audio_output ".into(),
    )];
    let mut current = selected.is_empty().then_some(0);
    for (id, name) in &outputs.devices {
        if id == selected {
            current = Some(items.len());
        }
        items.push((name.clone(), format!("pick audio_output {id}")));
    }
    if current.is_none() && outputs.fetched.is_some() {
        current = Some(items.len());
        items.push((
            tr(UNAVAILABLE).into_owned(),
            format!("pick audio_output {selected}"),
        ));
    }
    (items, current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;

    #[test]
    fn the_open_output_picker_uses_the_device_list_when_it_arrives() {
        let mut app = crate::assemble_app(
            crate::cli::Args::parse_from(["openomsi"]),
            Default::default(),
        );
        let (send, receive) = mpsc::channel();
        app.settings.audio_output = "chosen".into();
        app.menus.settings_cache.audio_outputs.pending = Some(receive);
        app.menus.admin_list = Some(vec![row(&app)]);
        app.menus.dropdown = super::super::dropdown_for(&app, 0, ACTION);
        assert_eq!(app.menus.dropdown.as_ref().unwrap().items.len(), 1);
        send.send(vec![("chosen".into(), "Speakers".into())])
            .unwrap();
        poll(&mut app);
        let dropdown = app.menus.dropdown.as_ref().unwrap();
        assert_eq!(dropdown.current, Some(1));
        assert_eq!(dropdown.items[1].0, "Speakers");
        assert!(
            app.menus.admin_list.as_ref().unwrap()[0]
                .0
                .contains("Speakers")
        );
    }
}
