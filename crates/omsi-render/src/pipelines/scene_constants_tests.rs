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
        compact_gl_constants(&mut compact, false);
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

/// Every source the renderer builds for Vulkan and DX12 takes all of the conservative
/// patterns, and still validates: a pattern that no longer matches would make an A/B run
/// compare the optimized form with itself.
#[test]
fn conservative_scene_branches_apply_to_every_native_source() {
    use wgpu::naga;
    let sources = [
        ("default", scene_shader_for(false, ArrayPath::Storage)),
        (
            "vulkan classic",
            classic_unpacked_varyings(scene_shader_for(false, ArrayPath::Storage)),
        ),
        ("dx12", scene_shader_dx12(ArrayPath::Storage)),
    ];
    for (name, source) in sources {
        let (conservative, applied) = conservative_scene_branches(source.clone());
        assert_eq!(applied, CONSERVATIVE_PATTERNS, "{name}");
        assert_ne!(source, conservative, "{name}");
        let module = naga::front::wgsl::parse_str(&conservative)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&conservative)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }
}

/// The phones' filter reads each sun shadow map once, on Android's Vulkan as on Metal.
#[test]
fn every_backend_of_a_phone_takes_the_phones_shadow_filter() {
    const CHILD: &str = "PHONE_SHADOWS_TEST_CHILD";
    let child = std::env::var_os(CHILD).is_some();
    if !child {
        let name = "every_backend_of_a_phone_takes_the_phones_shadow_filter";
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name, "--nocapture"])
            .env(CHILD, "1")
            .env("OMSI_PHONE_SHADOWS", "1")
            .status()
            .unwrap();
        assert!(status.success());
    }
    let phone = child || omsi_cfg::flags::OMSI_PHONE_SHADOWS.is_set();
    for (adapter, wide) in [
        ("Mali-G57 MC2 (Vulkan)", true),
        ("Mali-G57 MC2 (Vulkan)", false),
        ("Apple A18 Pro GPU (Metal)", true),
    ] {
        let source = scene_source(adapter, wide).replace("\r\n", "\n");
        for name in ["fn shadow_tent_near(", "fn shadow_tent_far("] {
            let body = source
                .split_once(name)
                .unwrap()
                .1
                .split_once("\n}")
                .unwrap()
                .0;
            let reads = body.matches("textureSampleCompareLevel(").count();
            assert_eq!(reads, if phone { 1 } else { 4 }, "{adapter} {name}");
            assert_eq!(
                body.contains("shadow_tent_place"),
                !phone,
                "{adapter} {name}"
            );
        }
    }
}
