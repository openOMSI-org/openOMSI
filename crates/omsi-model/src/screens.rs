//! `[htmltexture]` pages and `[navigatortexture]` screens: script texture slots that are not
//! the scripts' (see `docs/HTMLTEXTURE.md`, `docs/NAVIGATORTEXTURE.md`).

use super::*;

pub const NAVIGATOR_TEXTURE_MAX: i32 = 4096;

// (two sides of this size at four bytes a pixel still count in a `u32`)
const SCRIPT_TEXTURE_MAX: i32 = 16384;

/// A script, text or web texture's side as the file gives it.
pub(super) fn texture_side(r: &mut CfgReader<'_>) -> i32 {
    r.i32().min(SCRIPT_TEXTURE_MAX)
}

/// An openOMSI extension: Omsi.exe leaves such a slot an empty script texture.
#[derive(Debug, Clone, PartialEq)]
pub struct NavigatorTextureDef {
    pub script_index: usize,
    pub width: i32,
    pub height: i32,
    /// A variable the scripts do not have leaves the screen on, as no variable does.
    pub power_var: Option<String>,
    pub map_scale: f64,
    pub fixed_north: bool,
    pub no_nav_ui: bool,
    pub nav_center: bool,
    pub show_history: bool,
}

impl Default for NavigatorTextureDef {
    fn default() -> Self {
        Self {
            script_index: 0,
            width: 0,
            height: 0,
            power_var: None,
            map_scale: 1.0,
            fixed_north: false,
            no_nav_ui: false,
            nav_center: false,
            show_history: false,
        }
    }
}

impl NavigatorTextureDef {
    pub fn is_on(&self, var: impl Fn(&str) -> Option<f32>) -> bool {
        self.power_var
            .as_deref()
            .and_then(var)
            .is_none_or(|v| v != 0.0)
    }
}

impl Model {
    pub(super) fn reserve_script_texture(&mut self, width: i32, height: i32) -> usize {
        self.script_textures.push((width, height));
        self.script_textures.len() - 1
    }

    pub(super) fn bind_script_texture(&mut self, script_index: Option<usize>) {
        if let (Some(m), Some(i)) = (self.cur_matl(), script_index) {
            m.use_script_texture = Some(i as i32);
        }
    }

    /// The size is held to what every GPU can make a render target of.
    pub(super) fn parse_navigator_texture(&mut self, r: &mut CfgReader<'_>) {
        let width = r.i32().clamp(1, NAVIGATOR_TEXTURE_MAX);
        let height = r.i32().clamp(1, NAVIGATOR_TEXTURE_MAX);
        let power = r.param_line().trim();
        let power_var = (!power.is_empty()).then(|| power.to_string());
        let map_scale = r
            .param_line()
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (0.25..=4.0).contains(v))
            .unwrap_or(1.0);
        let fixed_north = r.param_line().trim() == "1";
        let no_nav_ui = r.param_line().trim() == "1";
        let nav_center = r.param_line().trim() == "1";
        let show_history = r.param_line().trim() == "1";
        let script_index = self.reserve_script_texture(width, height);
        self.navigator_textures.push(NavigatorTextureDef {
            script_index,
            width,
            height,
            power_var,
            map_scale,
            fixed_north,
            no_nav_ui,
            nav_center,
            show_history,
        });
    }

    pub(super) fn parse_use_navigator_texture(&mut self, r: &mut CfgReader<'_>) {
        let index = usize::try_from(r.i32())
            .ok()
            .and_then(|n| self.navigator_textures.get(n))
            .map(|d| d.script_index);
        self.bind_script_texture(index);
    }

    pub fn navigator_screen(&self, script_index: usize) -> Option<&NavigatorTextureDef> {
        self.navigator_textures
            .iter()
            .find(|n| n.script_index == script_index)
    }

    /// Neither a script nor an upload of pixels may fill such a slot.
    pub fn script_texture_drawn_by_game(&self, script_index: usize) -> bool {
        self.navigator_screen(script_index).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Model {
        Model::parse(&CfgFile::from_str("model.cfg", text))
    }

    #[test]
    fn a_navigator_screen_takes_a_script_texture_index() {
        let m = parse(
            "[scripttexture]\n64\n32\n\n[navigatortexture]\n800\n480\n\n[mesh]\nx.o3d\n\n[matl]\ngps.dds\n0\n[useNavigatorTexture]\n0\n",
        );
        assert_eq!(m.script_textures, vec![(64, 32), (800, 480)]);
        assert_eq!(
            m.navigator_textures,
            vec![NavigatorTextureDef {
                script_index: 1,
                width: 800,
                height: 480,
                ..Default::default()
            }]
        );
        assert_eq!(m.meshes[0].materials[0].use_script_texture, Some(1));
        assert!(m.script_texture_drawn_by_game(1) && !m.script_texture_drawn_by_game(0));
        assert!(m.navigator_screen(0).is_none());
    }

    #[test]
    fn the_power_variable_is_optional_and_the_next_keyword_is_still_read() {
        let m = parse(
            "[navigatortexture]\n400\n240\nelec_busbar_av\n[mesh]\nx.o3d\n[matl]\ngps.dds\n0\n[useNavigatorTexture]\n0\n",
        );
        assert_eq!(
            m.navigator_textures[0].power_var.as_deref(),
            Some("elec_busbar_av")
        );
        assert_eq!(
            m.meshes.len(),
            1,
            "the [mesh] after it is a keyword, not the variable"
        );
        assert_eq!(m.meshes[0].materials[0].use_script_texture, Some(0));
        let m = parse("[navigatortexture]\n400\n240\n[mesh]\nx.o3d\n");
        assert_eq!(m.navigator_textures[0].power_var, None);
        assert_eq!(m.meshes.len(), 1);
    }

    #[test]
    fn a_screens_size_is_held_to_what_a_gpu_can_make() {
        let m = parse("[navigatortexture]\n99999\n0\n");
        assert_eq!(
            (
                m.navigator_textures[0].width,
                m.navigator_textures[0].height
            ),
            (NAVIGATOR_TEXTURE_MAX, 1)
        );
        assert_eq!(
            m.script_textures,
            vec![(NAVIGATOR_TEXTURE_MAX, 1)],
            "the slot is made at that size too"
        );
    }

    #[test]
    fn a_script_or_text_textures_bytes_can_be_counted() {
        let m = parse(
            "[scripttexture]\n100000\n100000\n[htmltexture]\n2000000000\n64\nx.html\n[texttexture]\nv\nf\n100000\n32\n0\n255\n255\n255\n",
        );
        let max = SCRIPT_TEXTURE_MAX;
        assert!((max as u32).checked_mul(max as u32 * 4).is_some());
        assert_eq!(m.script_textures, vec![(max, max), (max, 64)]);
        assert_eq!(
            (m.text_textures[0].width, m.text_textures[0].height),
            (max, 32)
        );
    }

    #[test]
    fn screen_options_follow_the_optional_power_variable() {
        for power in ["power", ""] {
            let m = parse(&format!(
                "[navigatortexture]\n800\n480\n{power}\n2.5\n1\n1\n1\n[mesh]\nx.o3d\n"
            ));
            let def = &m.navigator_textures[0];
            assert_eq!(
                def.power_var.as_deref(),
                (!power.is_empty()).then_some(power)
            );
            assert_eq!(
                (def.map_scale, def.fixed_north, def.no_nav_ui),
                (2.5, true, true)
            );
            assert!(def.nav_center);
            assert_eq!(m.meshes.len(), 1);
        }
        let m = parse("[navigatortexture]\n800\n480\n\n0.5\n[mesh]\nx.o3d\n");
        assert_eq!(
            (
                m.navigator_textures[0].map_scale,
                m.navigator_textures[0].fixed_north,
                m.navigator_textures[0].no_nav_ui
            ),
            (0.5, false, false)
        );
        assert_eq!(m.meshes.len(), 1);
    }

    #[test]
    fn nav_center_is_optional_and_only_one_enables_it() {
        for (value, enabled) in [("", false), ("0", false), ("1", true), ("2", false)] {
            let m = parse(&format!(
                "[navigatortexture]\n800\n480\n\n1\n0\n0\n{value}\n[mesh]\nx.o3d\n"
            ));
            assert_eq!(m.navigator_textures[0].nav_center, enabled);
            assert_eq!(m.meshes.len(), 1);
        }
    }

    #[test]
    fn previous_path_option_is_optional_and_preserves_the_next_keyword() {
        for (value, enabled) in [("", false), ("0", false), ("1", true), ("2", false)] {
            let m = parse(&format!(
                "[navigatortexture]\n800\n480\n\n1\n0\n0\n0\n{value}\n[mesh]\nx.o3d\n"
            ));
            assert_eq!(m.navigator_textures[0].show_history, enabled);
            assert_eq!(m.meshes.len(), 1);
        }
    }

    #[test]
    fn invalid_map_scales_use_the_default() {
        for scale in [
            "", "0", "-1", "0.01", "0.249999", "4.000001", "1000000", "NaN", "inf", "-inf",
            "invalid",
        ] {
            let m = parse(&format!("[navigatortexture]\n800\n480\n\n{scale}\n0\n0\n"));
            assert_eq!(m.navigator_textures[0].map_scale, 1.0, "scale {scale:?}");
        }
        for scale in [0.25, 1.0, 4.0] {
            let m = parse(&format!("[navigatortexture]\n800\n480\n\n{scale}\n0\n0\n"));
            assert_eq!(m.navigator_textures[0].map_scale, scale);
        }
    }

    #[test]
    fn pages_and_screens_number_their_slots_together() {
        let m = parse(
            "[htmltexture]\n64\n32\nsign.html\n\n[navigatortexture]\n800\n480\n\n[htmltexture]\n64\n32\nother.html\n\n[mesh]\nx.o3d\n[matl]\na.dds\n0\n[useHtmlTexture]\n1\n[matl]\nb.dds\n0\n[useNavigatorTexture]\n0\n[matl]\nc.dds\n0\n[useNavigatorTexture]\n5\n",
        );
        assert_eq!(m.script_textures.len(), 3);
        assert_eq!(
            (
                m.html_textures[1].script_index,
                m.navigator_textures[0].script_index
            ),
            (2, 1)
        );
        let used: Vec<_> = m.meshes[0]
            .materials
            .iter()
            .map(|x| x.use_script_texture)
            .collect();
        assert_eq!(
            used,
            vec![Some(2), Some(1), None],
            "a screen that is not declared binds nothing"
        );
    }

    #[test]
    fn a_screen_is_on_while_its_variable_is_not_zero() {
        let always = NavigatorTextureDef::default();
        assert!(always.is_on(|_| Some(0.0)), "no variable: always on");
        let powered = NavigatorTextureDef {
            power_var: Some("power".into()),
            ..Default::default()
        };
        assert!(!powered.is_on(|_| Some(0.0)));
        assert!(powered.is_on(|n| (n == "power").then_some(1.0)));
        assert!(
            powered.is_on(|_| None),
            "a variable the scripts lack leaves it on"
        );
    }
}
