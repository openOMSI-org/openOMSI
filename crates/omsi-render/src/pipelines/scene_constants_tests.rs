use super::*;

/// Removing explicit GL defaults must resolve to the same WGSL specialization,
/// including cutout, sample coverage and painted terrain combinations.
#[test]
fn compact_gl_overrides_keep_shader_declared_values() {
    use wgpu::naga;
    let source = scene_shader_for(true, ArrayPath::Storage);
    let module = naga::front::wgsl::parse_str(&source).expect("GL scene source");
    for bits in 0..8 {
        let original = vec![
            ("ALPHA_TEST", (bits & 1) as f64),
            ("ALPHA_TO_COVERAGE", ((bits >> 1) & 1) as f64),
            ("TERRAIN_PAINT", ((bits >> 2) & 1) as f64),
        ];
        let mut compact = original.clone();
        compact_gl_constants(&mut compact);
        for (name, expected) in original {
            let value = compact
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, v)| *v);
            let actual = value.unwrap_or_else(|| {
                let variable = module
                    .overrides
                    .iter()
                    .find(|(_, variable)| variable.name.as_deref() == Some(name))
                    .unwrap()
                    .1;
                match module.global_expressions[variable.init.expect("WGSL default")] {
                    naga::Expression::Literal(naga::Literal::Bool(value)) => u8::from(value) as f64,
                    _ => panic!("expected a boolean shader default: {name}"),
                }
            });
            assert_eq!(actual, expected, "GL specialization {name}, case {bits}");
        }
    }
}

#[test]
fn conservative_scene_branches_parse() {
    let source = scene_shader_for(false, ArrayPath::Storage);
    let conservative = conservative_scene_branches(source.clone());
    assert_ne!(source, conservative);
    assert!(conservative.contains("let cloud = select(1.0, cloud_shadow_ratio"));
    assert!(conservative.contains("ground_e = ground_e + select"));
    wgpu::naga::front::wgsl::parse_str(&conservative).expect("conservative scene source");
}
