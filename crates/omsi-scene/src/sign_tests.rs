use super::*;

/// The depot's three signs (`tools/depot/build.py`): front, lobby and by the road.
#[test]
fn a_companys_name_fits_its_sign() {
    let ink = |height: usize, name: &str| {
        let tt = omsi_model::TextTexture {
            variable: "openomsi_company".into(),
            width: 1024,
            height: height as _,
            color: [255.0; 3],
            ..Default::default()
        };
        let img = helper_text_image(&tt, None, name).expect("drawn with the interface font");
        let at = |x: usize, y: usize| img.rgba[(y * 1024 + x) * 4 + 3] > 0;
        let rows: Vec<bool> = (0..height).map(|y| (0..1024).any(|x| at(x, y))).collect();
        let lines = rows.windows(2).filter(|w| !w[0] && w[1]).count();
        assert!(
            !rows[0] && !rows[height - 1],
            "{name} is cut off on {height}"
        );
        let wide = (0..1024).filter(|&x| (0..height).any(|y| at(x, y))).count();
        (lines, wide)
    };
    let long = "Société des Autobus de l'Évêché";
    for height in [93, 128, 256] {
        assert!(ink(height, "Havel").1 > 100);
        assert!(ink(height, long).1 > 600);
        ink(height, "Verkehrsbetriebegesellschaftsverbundsverwaltung");
    }
    assert_eq!(ink(93, "Havel").0, 1);
    assert!(
        ink(256, long).0 >= 2,
        "two lines where the sign is high enough"
    );
}
