//! Whether a bus's scripts give the game's arrival announcements the key they press (#3281).

use std::path::Path;

/// The script defines the trigger `IBIS_vor` (`{trigger:IBIS_vor}`), the IBIS forward key the
/// auto-announce presses. Headers as the script engine takes them: spaces inside the braces
/// trimmed, `trigger:` in that case exactly (as Omsi.exe, see omsi-script's compiler), the
/// name in any case. A script that is not there has none.
pub(crate) fn has_ibis_vor(script: &Path) -> bool {
    omsi_cfg::vfs::read(script).is_ok_and(|b| defines_ibis_vor(&b))
}

pub(crate) fn defines_ibis_vor(text: &[u8]) -> bool {
    let mut rest = text;
    while let Some(k) = rest.iter().position(|&c| c == b'{') {
        rest = &rest[k + 1..];
        let end = rest.iter().position(|&c| c == b'}').unwrap_or(rest.len());
        if let Some(name) = rest[..end].trim_ascii().strip_prefix(b"trigger:")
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
        // spaces inside the braces are trimmed as the game's lexer does; `trigger:` itself is
        // matched in its case, as the game's compiler (and Omsi.exe) does
        assert!(has("{ trigger:IBIS_vor }\r\n{end}"));
        assert!(!has("{TRIGGER:IBIS_vor}\r\n{end}"));
        assert!(!has("{Trigger:IBIS_vor}"));
        // its silent twin, another key, a macro of that name: none of them is the key
        assert!(!has("{trigger:IBIS_vor_stumm}\r\n{end}"));
        assert!(!has("{trigger:IBIS_0}{macro:IBIS_vor}"));
        assert!(!has(""));
    }
}
