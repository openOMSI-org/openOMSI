//! A display page started again for its memory.

use crate::htmltex::{HtmlRenderer, HtmlTexture, PageMemory, set_backend};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

static DEPOTS: AtomicUsize = AtomicUsize::new(0);

struct Page(bool);

impl HtmlRenderer for Page {
    fn set_vars(&mut self, _num: &[(String, f32)], _strs: &[(String, String)]) {}
    fn poll_frame(&mut self) -> Option<Vec<u8>> {
        None
    }
    fn take_events(&mut self) -> Vec<(String, f32)> {
        Vec::new()
    }
    fn set_depot(&mut self, _depot: &crate::vehicle_api::ApiValue) {
        if self.0 {
            DEPOTS.fetch_add(1, Relaxed);
        }
    }
    fn memory(&self) -> PageMemory {
        PageMemory {
            page: if self.0 { usize::MAX / 4 } else { 0 },
            pictures: 0,
        }
    }
}

#[test]
fn a_page_started_again_gets_its_depot_again() {
    set_backend(|_, _, html, _| Box::new(Page(html == "greedy")));
    let mut v = super::fuel::bus_with("", "");
    v.host.hof = Some(Default::default());
    v.html_textures = vec![HtmlTexture::new(0, 4, 4, "greedy")];
    v.update_html_textures();
    v.update_html_textures();
    assert_eq!(DEPOTS.load(Relaxed), 1);
    v.html_textures[0].look_at_the_next_update();
    v.update_html_textures();
    assert_eq!(DEPOTS.load(Relaxed), 2);
}
