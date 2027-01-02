//! The Xbox-type pads' buttons read through XInput, where gilrs may say nothing (#3806).

use super::*;

#[cfg(windows)]
impl Devices {
    pub(super) fn poll_xinput(
        &mut self,
        di_included: &[bool],
        gilrs_edges: &[(String, usize, bool)],
        out: &mut Vec<(String, usize, bool)>,
    ) {
        if !self.xinput_active() {
            return;
        }
        let refreshed;
        let di_included = match self.di.as_ref() {
            Some(d) if d.devices.len() != di_included.len() => {
                refreshed = self.di_included_flags(d);
                refreshed.as_slice()
            }
            _ => di_included,
        };
        let di_ref = self.di.as_ref();
        let wgi_pads: Vec<(String, [usize; 14])> = self
            .gilrs
            .as_ref()
            .into_iter()
            .flat_map(|g| g.gamepads())
            .filter(|(_, pad)| {
                gilrs_is_wgi_gamepad(pad)
                    && !di_ref.is_some_and(|d| di_slice_matches_pad(&d.devices, di_included, pad))
            })
            .map(|(_, pad)| (pad.name().to_string(), wgi_button_indices(&pad)))
            .collect();
        let refs: Vec<(&str, [usize; 14])> =
            wgi_pads.iter().map(|(n, idx)| (n.as_str(), *idx)).collect();
        let updates = self.xinput.poll(&refs);
        let twins = &mut self.silent_twins;
        push_xinput_updates(updates, twins, gilrs_edges, out, &mut self.pad_buttons);
    }
}

type XinputUpdate = (usize, String, Vec<(gilrs::Button, usize, bool)>);

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn push_xinput_updates(
    updates: Vec<XinputUpdate>,
    twins: &mut silent_twin::SilentTwins,
    gilrs_edges: &[(String, usize, bool)],
    out: &mut Vec<(String, usize, bool)>,
    pad_buttons: &mut Vec<(String, Option<String>, gilrs::Button, Option<usize>, bool)>,
) {
    for (_, name, edges) in updates {
        twins.hear_system();
        push_xinput_edges(gilrs_edges, &name, edges, out, pad_buttons);
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn push_xinput_edges(
    gilrs_edges: &[(String, usize, bool)],
    name: &str,
    edges: impl IntoIterator<Item = (gilrs::Button, usize, bool)>,
    out: &mut Vec<(String, usize, bool)>,
    pad_buttons: &mut Vec<(String, Option<String>, gilrs::Button, Option<usize>, bool)>,
) {
    for (btn, n, down) in edges {
        if gilrs_edges
            .iter()
            .any(|(gn, bn, gd)| gn == name && *bn == n && *gd == down)
        {
            continue;
        }
        out.push((name.to_string(), n, down));
        pad_buttons.push((name.to_string(), None, btn, Some(n), down));
    }
}
