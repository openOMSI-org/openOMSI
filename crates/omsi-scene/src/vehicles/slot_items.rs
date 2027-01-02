//! The generated pictures of a vehicle's material slot and the looks of its `[matl_item]`s.
use super::*;

/// The generated pictures (`[useTextTexture]`, `[useScriptTexture]`) of a slot, of its plain
/// material and of its item.
#[derive(Clone, Copy)]
pub(super) struct Generated {
    pub(super) text: Option<usize>,
    pub(super) script: Option<usize>,
    pub(super) text_base: Option<usize>,
    pub(super) script_base: Option<usize>,
    pub(super) text_item: Option<usize>,
    pub(super) script_item: Option<usize>,
}

impl Generated {
    /// [useTextTexture] replaces the material's texture by a generated one; after a
    /// [matl_change]'s [matl_item] it is the item's picture alone (the O530's ticket printer
    /// shows its text while the electrics are on, the plain field otherwise).
    pub(super) fn of(defs: &[&MaterialDef]) -> Generated {
        let itemised =
            defs.iter().any(|o| o.item) && defs.iter().any(|o| !o.item && o.change.is_some());
        let first = |index: fn(&MaterialDef) -> Option<i32>, item: Option<bool>| {
            defs.iter()
                .filter(|o| item.is_none_or(|i| o.item == i))
                .find_map(|o| index(o))
                .map(|i| i.max(0) as usize)
        };
        let of = |index: fn(&MaterialDef) -> Option<i32>| {
            let any = first(index, None);
            let base = if itemised {
                first(index, Some(false))
            } else {
                any
            };
            (any, base, first(index, Some(true)).or(base))
        };
        let (text, text_base, text_item) = of(|o| o.use_text_texture);
        let (script, script_base, script_item) = of(|o| o.use_script_texture);
        Generated {
            text,
            script,
            text_base,
            script_base,
            text_item,
            script_item,
        }
    }

    /// The same, with script texture `n` where the slot shows none.
    pub(super) fn or_script(mut self, n: Option<usize>) -> Generated {
        for s in [
            &mut self.script,
            &mut self.script_base,
            &mut self.script_item,
        ] {
            *s = s.or(n);
        }
        self
    }
}

/// The items of the slot's first [matl_change] after its first one. Each owns its
/// maps/colours; round(x) selects it. Sharing hid door item 2 / leaked its maps (#352), and
/// replaced item 1's boot picture with item 2's `\S:n` (#210). Later changes still merge into
/// item 1.
pub(super) fn later_items<'a>(slot: &[&'a MaterialDef]) -> Vec<&'a MaterialDef> {
    let mut changes = 0;
    let mut first = Vec::new();
    for o in slot {
        if !o.item && o.change.is_some() {
            changes += 1;
        } else if o.item && changes == 1 {
            first.push(*o);
        }
    }
    first.into_iter().skip(1).collect()
}

/// The pictures an item shows: its own, else the plain material's.
pub(super) struct ItemMaps {
    /// And whether it has an alpha channel.
    pub(super) night: Option<(TextureId, bool)>,
    pub(super) lightmap: Option<TextureId>,
    pub(super) script_trans: Option<usize>,
    pub(super) transmap: Option<(TextureId, bool)>,
}

/// What the items of a slot share with its plain material.
pub(super) struct ItemCx<'s> {
    pub(super) model: &'s omsi_model::Model,
    pub(super) m: &'s omsi_o3d::Material,
    /// The plain material and its records.
    pub(super) base: &'s Look,
    pub(super) plain: &'s [&'s MaterialDef],
    pub(super) alpha: &'s SlotAlpha,
    pub(super) generated: Generated,
    pub(super) textured: bool,
    pub(super) static_diffuse: bool,
    pub(super) env_mask: Option<TextureId>,
    pub(super) bump: Option<(TextureId, f32)>,
    /// Whether the light map of these records lights all over (see `is_white_lightmap`).
    pub(super) lm_white: &'s dyn Fn(&[&MaterialDef]) -> bool,
}

/// The look of the item of records `item`.
pub(super) fn item_look(cx: &ItemCx, item: &[&MaterialDef], maps: ItemMaps) -> Look {
    let ItemMaps {
        night,
        lightmap,
        script_trans,
        transmap,
    } = maps;
    let repair_body_depth = cx.alpha.repair_body_depth;
    let (text, script) = (cx.generated.text_item, cx.generated.script_item);
    let plain = &cx.base.extra;
    // `[matl_item]` inherits the base alpha mode. A transmap only supplies
    // the mask; it must not turn an otherwise opaque body variant into a
    // blended mesh (which makes the whole shared slot look like glass).
    // (An item block that never set `[matl_alpha]` carries OMSI's 0, not an
    // alpha of its own: read as one, a K++ panel's item - the half the
    // busbar switches to - was opaque, its `\S:n` mask cut nothing, and the
    // whole matrix was lit.)
    let alpha = if repair_body_depth {
        AlphaMode::Opaque
    } else {
        item.iter()
            .find(|o| o.alpha_set)
            .map(|o| alpha_mode(o.alpha))
            .unwrap_or(cx.base.alpha)
    };
    let (color, emissive, specular, ambient) = d3d_material(
        cx.m,
        item.iter()
            .find_map(|o| o.allcolor)
            .or(cx.plain.iter().find_map(|o| o.allcolor)),
        cx.textured,
    );
    let mut extra = material_extra(item, cx.env_mask, cx.bump, specular);
    extra.pbr = mesh_pbr(extra.pbr, cx.m);
    extra.ambient = Some(ambient);
    // (an item with no light map or glow of its own keeps its base's)
    if !own_light_slot(item) {
        extra.glow = plain.glow;
    }
    // (an item without a night map of its own keeps the plain one, lit the same way)
    extra.night_switched = night.is_some();
    extra.night_alpha = night_coverage(
        alpha,
        cx.alpha.cover,
        cx.static_diffuse,
        night.is_some_and(|(_, a)| a),
        transmap.is_some()
            || script_trans.is_some()
            || extra.transmap_declared
            || plain.transmap_declared,
        (text, script),
    );
    let page = script.and_then(|s| cx.model.html_page(s));
    // (the item's `\S:n` - or a page's own dot mask - keeps it an LED panel: `MaterialExtra::led`)
    (extra.led, extra.led_sign) = (
        (script_trans.is_some() || (page.is_some() && transmap.is_some()))
            && if item.iter().any(|o| o.lightmap.is_some()) {
                (cx.lm_white)(item)
            } else {
                (cx.lm_white)(cx.plain)
            },
        page.is_some(),
    );
    // (a page's `lit` word reaches the item too: a surface, an LED page's dots apart)
    extra.screen =
        (script.is_some() || script_trans.is_some()) && (extra.led || !page.is_some_and(|p| p.lit));
    apply_led_glow_effect(
        &mut extra,
        if led_glow_effect(item).is_some() {
            item
        } else {
            cx.plain
        },
    );
    extra.writes_depth = plain.writes_depth && !extra.no_z_write;
    extra.no_z_write |= plain.no_z_write;
    extra.no_z_check |= plain.no_z_check;
    extra.glass |= plain.glass;
    extra.wheel = plain.wheel;
    if repair_body_depth {
        extra.no_z_check = false;
    }
    Look {
        alpha,
        color,
        emissive,
        unlit: false,
        lit: page.is_some_and(|p| p.lit),
        diffuse: None,
        transmap,
        night: night.map(|(id, _)| id),
        lightmap,
        envmap: cx.base.envmap,
        extra,
        dyn_tex: DynTex {
            text,
            script,
            script_trans,
            address: cx.base.dyn_tex.address,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_switched_items_text_is_not_the_plain_materials() {
        let plain = MaterialDef {
            change: Some(Default::default()),
            ..Default::default()
        };
        let item = |text| MaterialDef {
            item: true,
            use_text_texture: Some(text),
            ..Default::default()
        };
        let (one, two) = (item(3), item(4));
        let g = Generated::of(&[&plain, &one, &two]);
        assert_eq!((g.text, g.text_base, g.text_item), (Some(3), None, Some(3)));
        let g = Generated::of(&[&one]);
        assert_eq!(g.text_base, Some(3));
        assert!(std::ptr::eq(later_items(&[&plain, &one, &two])[0], &two));
        assert!(later_items(&[&one, &two]).is_empty());
    }

    #[test]
    fn an_item_of_a_pane_writes_depth_as_the_pane_does_unless_it_says_otherwise() {
        let base = Look {
            alpha: AlphaMode::Blend,
            color: [1.0; 4],
            emissive: [0.0; 3],
            unlit: false,
            lit: false,
            diffuse: None,
            transmap: None,
            night: None,
            lightmap: None,
            envmap: None,
            extra: MaterialExtra {
                no_z_write: true,
                writes_depth: true,
                ..Default::default()
            },
            dyn_tex: DynTex::default(),
        };
        let alpha = SlotAlpha {
            alpha: AlphaMode::Blend,
            declared_alpha: AlphaMode::Blend,
            dirt_overlay: false,
            cover: false,
            see_through: false,
            transparent_layer_hint: true,
            named_body: false,
            has_volume: false,
            repair_body_depth: false,
            tint_cut: false,
        };
        let cx = ItemCx {
            model: &omsi_model::Model::default(),
            m: &omsi_o3d::Material::default(),
            base: &base,
            plain: &[],
            alpha: &alpha,
            generated: Generated::of(&[]),
            textured: true,
            static_diffuse: true,
            env_mask: None,
            bump: None,
            lm_white: &|_| false,
        };
        let written = |no_z_write| {
            let item = MaterialDef {
                item: true,
                no_z_write,
                ..Default::default()
            };
            let maps = ItemMaps {
                night: None,
                lightmap: None,
                script_trans: None,
                transmap: None,
            };
            item_look(&cx, &[&item], maps).extra.writes_depth
        };
        assert!(written(false));
        assert!(!written(true));
    }
}
