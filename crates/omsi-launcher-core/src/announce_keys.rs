//! Whether a bus's scripts give the game's arrival announcements the key they press (#3281).

use std::path::Path;

/// The script defines the trigger `IBIS_vor` (`{trigger:IBIS_vor}`), the IBIS forward key the
/// auto-announce presses. Headers as the script engine takes them: spaces inside the braces
/// trimmed, `trigger:` and the name in any case (as omsi-script's compiler reads them, and
/// openOMSI up to 0.3.58). A script that is not there has none.
pub(crate) fn has_ibis_vor(script: &Path) -> bool {
    omsi_cfg::vfs::read(script).is_ok_and(|b| defines_ibis_vor(&b))
}

pub(crate) fn defines_ibis_vor(text: &[u8]) -> bool {
    let mut rest = text;
    while let Some(k) = rest.iter().position(|&c| c == b'{') {
        rest = &rest[k + 1..];
        let end = rest.iter().position(|&c| c == b'}').unwrap_or(rest.len());
        let header = rest[..end].trim_ascii();
        if let Some((word, name)) = header.split_at_checked(b"trigger:".len())
            && word.eq_ignore_ascii_case(b"trigger:")
            && name.trim_ascii().eq_ignore_ascii_case(b"IBIS_vor")
        {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_forward_key_is_found_by_its_trigger() {
        let has = |s: &str| super::defines_ibis_vor(s.as_bytes());
        assert!(has(
            "{frame}\r\n{end}\r\n{trigger:IBIS_vor}\r\n(M.L.ibis_next)\r\n{end}"
        ));
        assert!(has("{trigger: ibis_VOR }"));
        // spaces inside the braces are trimmed as the game's lexer does; `trigger:` in any
        // case, as the game's compiler reads it
        assert!(has("{ trigger:IBIS_vor }\r\n{end}"));
        assert!(has("{TRIGGER:IBIS_vor}\r\n{end}"));
        assert!(has("{Trigger:IBIS_vor}"));
        // its silent twin, another key, a macro of that name: none of them is the key
        assert!(!has("{trigger:IBIS_vor_stumm}\r\n{end}"));
        assert!(!has("{trigger:IBIS_0}{macro:IBIS_vor}"));
        assert!(!has(""));
    }

    /// The badge says what the game does: each header is compiled by the game's own script
    /// compiler, and the detector finds `IBIS_vor` exactly where the compiled program has
    /// that trigger (`{TRIGGER:...}` included: the compiler takes it in any case).
    #[test]
    fn the_detector_agrees_with_the_games_compiler() {
        let dir = std::env::temp_dir().join(format!("omsi-announce-keys-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (k, header) in [
            "{trigger:IBIS_vor}",
            "{trigger: ibis_VOR }",
            "{ trigger:IBIS_vor }",
            "{TRIGGER:IBIS_vor}",
            "{Trigger:IBIS_vor}",
            "{trigger:IBIS_vor_stumm}",
            "{macro:IBIS_vor}",
        ]
        .into_iter()
        .enumerate()
        {
            let script = format!("{header}\r\n1 (S.L.x)\r\n{{end}}\r\n");
            let osc = dir.join(format!("s{k}.osc"));
            let vars = dir.join(format!("v{k}.txt"));
            std::fs::write(&osc, &script).unwrap();
            std::fs::write(&vars, "x\r\n").unwrap();
            let program = omsi_script::compile::compile(&omsi_script::compile::CompileInput {
                varlists: vec![vars],
                scripts: vec![osc],
                ..Default::default()
            });
            assert_eq!(
                super::defines_ibis_vor(script.as_bytes()),
                program.trigger("IBIS_vor").is_some(),
                "{header}"
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
