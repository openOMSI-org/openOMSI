//! The translated loading tips, timed independently of rendering.
use std::time::Duration;

pub const LOADING_TIPS: [&str; 40] = [
    "Shift+U puts the bus into service: the electrics, the engine and the lights in one go",
    "F1 is the driver's seat, F2 the passengers' view, F3 outside the bus and F4 the free camera",
    "Esc opens the menu: the options, the line and tour, saving and the photo mode",
    "Shift+N switches the navigator between the map, the map with the next stops, and off",
    "Insert shows the timetable of your trip",
    "Shift+M opens the city map",
    "P pauses the game; Alt+S saves the situation",
    "Shift+Y shows the information bar: the time, the speed, the temperatures and the next stop",
    "Alt+U hides the whole interface for a clear view; press it again to bring it back",
    "Tap Alt for the quick menu: the most used actions in one place",
    "Shift+1, Shift+2 and so on open and close the doors, counted from front to back",
    "Z and C are the indicators and X the hazard lights; the same key turns them off again",
    "Ctrl+F3 starts the cinematic camera, which cuts between shots of your bus",
    "Alt+F switches on your flashlight, which shines where you look",
    "O steers the bus with the mouse; press it again to go back to the keys",
    "Num 0 is the cruise control: it holds your speed until you brake",
    "Roll the mouse wheel over a knob in the cockpit to turn it",
    "Hold the right mouse button to look round; Space looks straight ahead again",
    "Ctrl+M shows or hides the mirror panels; Ctrl+Shift+M arranges them",
    "Ctrl+Alt+arrow keys aim the mirror you are looking at; every bus keeps its own setting",
    "Full bus? There is always room for one more, but it pulls away more slowly and takes longer to stop",
    "Passengers complain about rough driving and may get off at the next stop: brake gently",
    "Nobody gets on? Check the destination display: people only board a bus that goes their way",
    "No ticket printer on the bus? T sells the ticket the passenger asks for",
    "Ctrl+T hands out the change and Shift+T takes it back",
    "The bus does not move? The notes in the top-left corner say why",
    "Ctrl+Shift+H skips a stop you cannot reach, and the IBIS moves on with it",
    "The game menu refuels and washes the bus at a petrol station or in the depot's wash yard",
    "The clock, the weather, the traffic and the passengers can be changed in the game menu",
    "Ctrl+Shift+G gets you up from the driver's seat, once the options allow it",
    "On foot, G at a bus door takes a passenger seat: let somebody else drive for once",
    "In the free camera, Ctrl+click on the ground moves the bus to the nearest street",
    "Talk to the driver only when necessary; for everything else, multiplayer has a voice chat in the options",
    "Ctrl+F12 opens the photo mode: lens, colours, film looks and depth of field",
    "Ctrl+Shift+P takes a screenshot; it goes into the Screenshots folder",
    "Put your own pictures into the LoadingBackgrounds folder to see them on this screen",
    "The Journeys folder keeps a log of every duty: each stop with its planned and actual time",
    "Shift+R tunes the bus's radio to the next station",
    "The remote cockpit shows the map and the timetable on a second monitor or a tablet",
    "A gamepad works right away: the left stick steers, the triggers are the throttle and the brake",
];

pub(super) struct Tips {
    entries: Vec<String>,
    first: usize,
    key: Option<(usize, u32, u32)>,
    lines: Vec<String>,
}

impl Tips {
    pub(super) fn new(translate: fn(&str) -> String) -> Self {
        Self {
            entries: LOADING_TIPS.iter().map(|tip| translate(tip)).collect(),
            first: fastrand::usize(..LOADING_TIPS.len()),
            key: None,
            lines: Vec::new(),
        }
    }

    pub(super) fn layout(
        &mut self,
        elapsed: Duration,
        dimensions: (u32, u32),
        max_width: f32,
        measure: impl Fn(&str) -> f32,
    ) -> (&[String], f32) {
        let seconds = elapsed.as_secs_f64();
        let index = (self.first + (seconds / 6.0) as usize) % self.entries.len();
        let key = (index, dimensions.0, dimensions.1);
        if self.key != Some(key) {
            self.lines = wrap_tip(&self.entries[index], max_width, measure);
            self.key = Some(key);
        }
        let position = (seconds % 6.0) as f32;
        let opacity = (position / 0.4).min((6.0 - position) / 0.4).clamp(0.0, 1.0);
        (&self.lines, opacity)
    }
}

fn wrap_tip(text: &str, width: f32, measure: impl Fn(&str) -> f32) -> Vec<String> {
    if measure(text) <= width {
        return vec![text.to_owned()];
    }
    let end = text
        .char_indices()
        .find(|(i, ch)| measure(&text[..i + ch.len_utf8()]) > width)
        .map_or(text.len(), |(i, _)| i);
    let split = if text[end..].starts_with(char::is_whitespace) {
        end
    } else {
        text[..end]
            .rfind(char::is_whitespace)
            .filter(|index| *index > 0)
            .unwrap_or(end)
    };
    let first = text[..split].trim_end().to_owned();
    let mut second = text[split..].trim_start().to_owned();
    if measure(&second) > width {
        while !second.is_empty() && measure(&format!("{second}…")) > width {
            second.pop();
        }
        second.push('…');
    }
    vec![first, second]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tips_rotate_by_elapsed_time_and_keep_translations() {
        let mut tips = Tips::new(|text| format!("translated {text}"));
        tips.first = 0;
        let measure = |text: &str| text.chars().count() as f32;
        let (lines, opacity) = tips.layout(Duration::from_secs(1), (1280, 720), 1000.0, measure);
        assert_eq!(lines[0], format!("translated {}", LOADING_TIPS[0]));
        assert_eq!(opacity, 1.0);
        let (lines, opacity) = tips.layout(Duration::from_secs(6), (1280, 720), 1000.0, measure);
        assert_eq!(lines[0], format!("translated {}", LOADING_TIPS[1]));
        assert_eq!(opacity, 0.0);
        let round = Duration::from_secs(LOADING_TIPS.len() as u64 * 6 + 1);
        let (lines, _) = tips.layout(round, (1280, 720), 1000.0, measure);
        assert_eq!(lines[0], format!("translated {}", LOADING_TIPS[0]));
    }

    // (a tip missing there, or worded otherwise, would stay English in every language)
    #[test]
    fn every_tip_is_an_interface_text_and_comes_once() {
        // (a checkout on Windows ends the lines with CR LF)
        let texts = include_str!("../../omsi-app/locales/app.yml").replace("\r\n", "\n");
        for (i, tip) in LOADING_TIPS.iter().enumerate() {
            assert!(texts.contains(&format!("\n\"{tip}\":\n")), "{tip}");
            assert!(!LOADING_TIPS[..i].contains(tip), "{tip}");
        }
    }

    #[test]
    fn narrow_tips_wrap_and_clip_at_unicode_boundaries() {
        let measure = |text: &str| text.chars().count() as f32;
        let lines = wrap_tip("Uma dica comprida para o ônibus", 17.0, measure);
        assert_eq!(lines, ["Uma dica comprida", "para o ônibus"]);
        let lines = wrap_tip("請按這些按鍵開啟選單並顯示地圖", 5.0, measure);
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| measure(line) <= 5.0));
        assert!(lines[1].ends_with('…'));
    }
}
