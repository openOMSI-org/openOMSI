//! The built-in backend of `[htmltexture]`: an HTML/CSS/JavaScript engine that needs no
//! browser, so it runs the same on every desktop and on Android. What a page may use is
//! written in `docs/HTMLTEXTURE.md`.
//!
//! # Layout of this crate
//! * `dom`: the HTML parser, the selectors and the CSS parser. `style`: computed style and
//!   values. `layout`: block flow, inline text, flexbox, positions. `canvas`: pixels and the
//!   painter.
//! * `page`: a page running - its state, the host primitives (`__host`) and the script context.
//!   The scripts run in Boa; `prelude.js` makes the browser objects (`document`, events, timers,
//!   `window.omsi`) out of those primitives.
//! * `renderer`: [`EngineRenderer`], the [`HtmlRenderer`] backend. Boa's context is not `Send`, so a
//!   page lives on a thread of its own and each call is a round trip to it.
//!
//! The page talks to the vehicle through `window.omsi`:
//! * the host calls `window.omsi.update({ num: {name: value}, str: {name: "text"}, vars, vehicle })`
//!   with the script variables that changed (all of them on the first call);
//! * the page calls `window.omsi.setVar(name, value)` to write a script variable back and
//!   `window.omsi.trigger(name)` to press a trigger of the vehicle's scripts;
//! * `window.omsi.vehicle`, `.vars.num`/`.str`, `.getVar(name)`, `.time`, `.date`, `.locale`,
//!   `.depot`, `.departures`/`.getDepartures(stop)` and the IBIS requests `.setRoute`, `.setLine`,
//!   `.setDestination`, `.setNextStop`, `.clearLine` are described in `docs/HTMLTEXTURE.md` and
//!   [`omsi_sim::vehicle_api`].
//! * a press on the texture ([`HtmlRenderer::pointer`]) becomes `pointerdown`, `mousedown`,
//!   `pointerup`, `mouseup` and `click` events on the element under it, bubbling up.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use omsi_sim::htmltex::{HtmlRenderer, PointerKind};
use std::collections::HashMap;
use std::sync::Arc;

mod canvas;
mod dom;
mod grid;
mod layout;
mod page;
mod renderer;
mod style;

use canvas::*;
use dom::*;
use layout::*;
use omsi_htmlengine::{fonts::*, images::*};
use style::*;

pub use renderer::EngineRenderer;

/// Whether the page runs on this (the modern) engine instead of the classic `omsi-htmlengine`
/// one: it asks with `<meta name="omsi-engine" content="modern">`, or the player forces it for
/// every page with `OMSI_HTML_ENGINE=modern`. Pages that say nothing keep the classic engine, so
/// no existing display changes.
pub fn wanted(html: &str) -> bool {
    if omsi_cfg::flags::OMSI_HTML_ENGINE
        .var()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("modern"))
    {
        return true;
    }
    // (the page's own parser: comments, scripts and style sheets are not elements, and an
    // attribute must be the whole value, not a part of one)
    let dom = Dom::parse(html);
    dom.nodes.iter().any(|n| {
        let attr = |k: &str| n.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.trim());
        n.tag == "meta"
            && attr("name").is_some_and(|v| v.eq_ignore_ascii_case("omsi-engine"))
            && attr("content").is_some_and(|v| v.eq_ignore_ascii_case("modern"))
    })
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_css;
#[cfg(test)]
mod tests_js;

#[cfg(test)]
mod tests_select {
    use super::wanted;

    #[test]
    fn only_a_page_that_asks_gets_the_modern_engine() {
        assert!(!wanted(
            "<html><body><p>old</p><script>var a=1;</script></body></html>"
        ));
        assert!(!wanted("<meta name=\"viewport\" content=\"modern\">"));
        assert!(wanted(
            "<head><meta name=\"omsi-engine\" content=\"modern\"></head>"
        ));
        assert!(wanted("<META content='modern' NAME='omsi-engine' >"));
        assert!(!wanted("<meta name=\"omsi-engine\" content=\"classic\">"));
        // text that only looks like the element
        assert!(!wanted(
            "<!-- <meta name=\"omsi-engine\" content=\"modern\"> --><p>old</p>"
        ));
        assert!(!wanted(
            "<script>var s = '<meta name=\"omsi-engine\" content=\"modern\">';</script>"
        ));
        assert!(!wanted(
            "<style>/* <meta name=\"omsi-engine\" content=\"modern\"> */</style>"
        ));
        assert!(!wanted(
            "<meta name=\"omsi-engine-other\" content=\"modern\">"
        ));
        assert!(!wanted(
            "<meta name=\"omsi-engine\" content=\"modernized\">"
        ));
        assert!(!wanted(
            "<p data-x='<meta name=\"omsi-engine\" content=\"modern\">'>text</p>"
        ));
        assert!(wanted(
            "<html><head><title>t</title><!-- note --><meta name=\"omsi-engine\" content=\" Modern \"></head></html>"
        ));
    }
}
