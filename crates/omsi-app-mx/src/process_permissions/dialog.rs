use glam::Vec2;
use omsi_plugin::api::process::{ProcessDecision, ProcessPrompt, PromptKind};
use omsi_ui::{Color, Rect, Weight, kit::ButtonKind, paint::Align, theme::*};

#[derive(Default)]
pub(crate) struct DialogState {
    prompt: Option<u64>,
    pub(super) expanded: bool,
}

pub(super) const SUMMARY: &str = "Plugin {plugin} wants to run {app} with {count} argument(s).";
pub(super) const FULL_SUMMARY: &str =
    "Plugin {plugin} asks for full access to this computer and to the game.";
pub(super) const FULL_TITLE: &str = "Plugin full access";
pub(super) const FULL_WARNING: &str = "With full access a plugin leaves the sandbox: it can read and change every file of your account, use the network, run programs and change anything in the game. Only allow plugins you trust as much as a program you install.";
pub(super) const FULL_CHOICES: &str = "Allow once gives full access until the game ends. Always allow remembers it until the plugin's code changes. Deny keeps the plugin in the sandbox for this session.";

fn title(prompt: &ProcessPrompt) -> &'static str {
    match prompt.kind {
        PromptKind::FullAccess => FULL_TITLE,
        PromptKind::Process => "Plugin process permission",
    }
}

pub(super) fn summary(prompt: &ProcessPrompt, tr: impl Fn(&str) -> String) -> String {
    let app = prompt
        .file
        .file_name()
        .unwrap_or(prompt.file.as_os_str())
        .to_string_lossy();
    let values = [
        ("plugin", clean(&prompt.plugin)),
        ("app", clean(&app)),
        ("count", prompt.args.len().to_string()),
    ];
    // Substitute only the template: braces inside a plugin name stay literal.
    let template = tr(match prompt.kind {
        PromptKind::FullAccess => FULL_SUMMARY,
        PromptKind::Process => SUMMARY,
    });
    let mut result = String::new();
    for (i, part) in template.split('{').enumerate() {
        if i == 0 {
            result.push_str(part);
            continue;
        }
        if let Some((value, tail)) = values.iter().find_map(|(key, value)| {
            part.strip_prefix(&format!("{key}}}"))
                .map(|tail| (value, tail))
        }) {
            result.push_str(value);
            result.push_str(tail);
        } else {
            result.push('{');
            result.push_str(part);
        }
    }
    result
}

fn clean(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
                c.escape_default().collect::<Vec<_>>()
            } else {
                vec![c]
            }
        })
        .collect()
}
// Break long file paths as well as words; no part of the executable path is omitted.
fn wrapped(ui: &omsi_ui::kit::Ui, text: &str, width: f32) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for c in text.chars() {
        if c == '\n' {
            out.push(c);
            line.clear();
            continue;
        }
        line.push(c);
        if ui.fonts.width_as_is(&line, 14.0, Weight::Regular) > width {
            out.push('\n');
            line.clear();
            line.push(c);
        }
        out.push(c);
    }
    out
}

// Translate only interface text, never plugin names, paths or arguments.
pub(super) fn details(prompt: &ProcessPrompt, tr: impl Fn(&str) -> String) -> String {
    if prompt.kind == PromptKind::FullAccess {
        return format!(
            "{} {}\n\n{} {}",
            tr("Plugin entry:"),
            clean(&prompt.entry.to_string_lossy()),
            tr("Code fingerprint:"),
            clean(prompt.args.first().map(String::as_str).unwrap_or(""))
        );
    }
    format!(
        "{}\n{}\n\n{} {}\n\n{} {}\n{} {}",
        tr("Application path:"),
        clean(&prompt.file.to_string_lossy()),
        tr("Plugin entry:"),
        clean(&prompt.entry.to_string_lossy()),
        tr("Arguments:"),
        clean(&format!("{:?}", prompt.args)),
        tr("Working directory:"),
        prompt
            .cwd
            .as_deref()
            .map(clean)
            .unwrap_or_else(|| tr("Inherited from the game"))
    )
}
pub(super) fn content(
    prompt: &ProcessPrompt,
    expanded: bool,
    tr: impl Fn(&str) -> String,
) -> String {
    let mut text = summary(prompt, &tr);
    if expanded {
        text.push_str("\n\n");
        text.push_str(&details(prompt, &tr));
    }
    if prompt.kind == PromptKind::FullAccess {
        text.push_str(&format!("\n\n{}\n\n{}", tr(FULL_WARNING), tr(FULL_CHOICES)));
        return text;
    }
    text.push_str(&format!("\n\n{}\n\n{}",
        tr("This program runs with your account's permissions. Only allow programs you trust."),
        tr("Allow once permits this launch. Always allow remembers this plugin and file until their content changes. Deny blocks all native helpers for this plugin for this session.")));
    text
}

pub(super) fn draw(
    ui: &mut omsi_ui::kit::Ui,
    prompt: &ProcessPrompt,
    state: &mut DialogState,
) -> Option<ProcessDecision> {
    if state.prompt != Some(prompt.id) {
        state.prompt = Some(prompt.id);
        state.expanded = false;
    }
    let screen = Rect::new(0.0, 0.0, ui.size.x, ui.size.y);
    ui.solid(screen);
    ui.p().rect(screen, Color([0.0, 0.0, 0.0, 0.65]));
    let w = (ui.size.x - 24.0).clamp(240.0, 680.0);
    let h = (ui.size.y - 24.0).clamp(240.0, 440.0);
    let r = Rect::new((ui.size.x - w) * 0.5, (ui.size.y - h) * 0.5, w, h);
    let narrow = w < 480.0;
    ui.panel(r);
    let mut title_size = if narrow { 14.0 } else { 21.0 };
    while title_size > 10.0
        && ui.width(&omsi_ui::tr(title(prompt)), title_size, Weight::Bold) > r.w - 40.0
    {
        title_size -= 0.5;
    }
    ui.text(
        title(prompt),
        Vec2::new(r.x + 20.0, r.y + 32.0),
        title_size,
        Weight::Bold,
        th().text,
        Align::Left,
    );
    let footer = if narrow { 132.0 } else { 92.0 };
    let area = Rect::new(r.x + 20.0, r.y + 48.0, r.w - 40.0, r.h - footer - 60.0);
    let content = content(prompt, state.expanded, |key| omsi_ui::tr(key).into_owned());
    let content = wrapped(ui, &content, area.w - 20.0);
    ui.scroll_area(
        &format!("process-details-{}-{}", prompt.id, state.expanded),
        area,
        &mut |ui, body| {
            ui.paragraph_as_is(
                &content,
                Vec2::new(body.x, body.y),
                body.w - 16.0,
                14.0,
                Weight::Regular,
                th().text,
            )
        },
    );
    if ui.button(
        &format!("process-{}-details", prompt.id),
        Rect::new(
            r.x + 20.0,
            r.y + r.h - footer,
            r.w - 40.0,
            if narrow { 24.0 } else { 32.0 },
        ),
        if state.expanded {
            "Hide details"
        } else {
            "Details"
        },
        None,
        ButtonKind::Normal,
    ) {
        state.expanded = !state.expanded;
    }
    let bw = if narrow {
        r.w - 40.0
    } else {
        (r.w - 56.0) / 3.0
    };
    for (i, label, choice, style) in [
        (
            0,
            "Allow once",
            ProcessDecision::AllowOnce,
            ButtonKind::Normal,
        ),
        (
            1,
            "Always allow",
            ProcessDecision::AlwaysAllow,
            ButtonKind::Normal,
        ),
        (2, "Deny", ProcessDecision::Deny, ButtonKind::Primary),
    ] {
        if ui.button(
            &format!("process-{}-{i}", prompt.id),
            Rect::new(
                r.x + 20.0 + if narrow { 0.0 } else { (bw + 8.0) * i as f32 },
                r.y + r.h - footer + if narrow { 32.0 + 28.0 * i as f32 } else { 40.0 },
                bw,
                if narrow { 24.0 } else { 32.0 },
            ),
            label,
            None,
            style,
        ) {
            return Some(choice);
        }
    }
    None
}
