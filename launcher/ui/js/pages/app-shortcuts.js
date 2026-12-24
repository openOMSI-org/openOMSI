// The game's own shortcuts (its Controls page's "App shortcuts"): the table and the rules of
// crates/omsi-input/src/shortcuts.rs, kept in the settings as `id=chord;id=off`. A test holds
// the table against the game's.

/** [id, label, default chord], in the order in which conflicts are settled. */
export const SHORTCUTS = [
  ['mouse_steering', 'Steering with the mouse', 'O'],
  ['change_switch', 'Change switch', 'J'],
  ['camera_prev', 'Previous interior camera', 'Ctrl+Left'],
  ['camera_next', 'Next interior camera', 'Ctrl+Right'],
  ['screenshot', 'Screenshot', 'Ctrl+Shift+P'],
  ['photo', 'Photo mode', 'Ctrl+F12'],
  ['screenshot_alt', 'Screenshot (second key)', 'F12'],
  ['skip_stop', 'Skip the next stop', 'Ctrl+Shift+H'],
  ['trolley', 'Trolley poles', 'Ctrl+R'],
  ['editor', 'Object editor', 'Ctrl+Shift+E'],
  ['pause', 'Pause', 'P'],
  ['quicksave', 'Quicksave', 'Alt+S'],
  ['cruise', 'Cruise control', 'Num0'],
  ['flashlight', 'Flashlight', 'Alt+F'],
  ['info_bar', 'Information bar', 'Shift+Y'],
  ['timetable', 'Timetable window', 'Insert'],
  ['timetable_camera', 'Timetable camera', ''],
  ['cabin_temperature', 'Passenger compartment to 20 °C', ''],
  ['wave', 'Wave to other drivers', ''],
  ['replay', 'Replay', ''],
  ['devtools', 'Developer tools', 'Ctrl+Shift+D'],
  ['mirror_toggle', 'Mirror panels', 'Ctrl+M'],
  ['mirror_edit', 'Mirror panel editor', 'Ctrl+Shift+M'],
  ['fullscreen', 'Toggle fullscreen', 'Alt+Enter'],
  ['tutorial_hide', 'Hide the tutorial', 'Ctrl+T'],
  ['indicator_left', 'Left indicator', 'Z'],
  ['indicator_hazard', 'Hazard lights', 'X'],
  ['indicator_right', 'Right indicator', 'C'],
  ['saloon_lights', 'All saloon lights', 'I'],
  ['view_driver', 'Driver\'s view', 'F1'],
  ['view_passenger', 'Passenger view', 'F2'],
  ['view_outside', 'Outside view', 'F3'],
  ['view_free', 'Free camera', 'F4'],
  ['view_cinematic', 'Cinematic camera', 'Ctrl+F3'],
  ['service', 'Put the bus into service', 'Shift+U'],
  ['pantograph', 'Pantograph', 'Shift+P'],
  ['radio_next', 'Next radio station', 'Shift+R'],
  ['map', 'City map', 'Shift+M'],
  ['navigator_cycle', 'Cycle the navigator', 'Shift+N'],
  ['where_am_i', 'Where am I?', 'Ctrl+F11'],
  ['career_summary', 'Save the personnel file', 'F9'],
  ['door_1', 'Door 1', 'Shift+1'],
  ['door_2', 'Door 2', 'Shift+2'],
  ['door_3', 'Door 3', 'Shift+3'],
  ['door_4', 'Door 4', 'Shift+4'],
  ['door_5', 'Door 5', 'Shift+5'],
  ['door_6', 'Door 6', 'Shift+6'],
  ['door_7', 'Door 7', 'Shift+7'],
  ['door_8', 'Door 8', 'Shift+8'],
  ['door_9', 'Door 9', 'Shift+9'],
  ['give_change_0001', 'Give change: 0.01', ''],
  ['give_change_0002', 'Give change: 0.02', ''],
  ['give_change_0005', 'Give change: 0.05', ''],
  ['give_change_0010', 'Give change: 0.10', ''],
  ['give_change_0020', 'Give change: 0.20', ''],
  ['give_change_0050', 'Give change: 0.50', ''],
  ['give_change_0100', 'Give change: 1.00', ''],
  ['give_change_0200', 'Give change: 2.00', ''],
  ['give_change_0500', 'Give change: 5.00', ''],
  ['give_change_1000', 'Give change: 10.00', ''],
  ['give_change_2000', 'Give change: 20.00', ''],
  ['give_change_5000', 'Give change: 50.00', ''],
];

/** `id=chord;id=off` as a map of the player's own choices (the chord's text, null: off).
 * Unknown ones are dropped, and so is a chord `readable` does not know, as the game does. */
export function choices(text, readable = () => true) {
  const out = new Map();
  for (const entry of (text || '').split(';')) {
    const cut = entry.indexOf('=');
    if (cut < 0) continue;
    const name = entry.slice(0, cut).trim().toLowerCase();
    const chord = entry.slice(cut + 1).trim();
    if (!SHORTCUTS.some(([id]) => id === name)) continue;
    if (chord.toLowerCase() !== 'off' && !readable(chord)) continue;
    // (a later line for the same shortcut replaces an earlier one, and its place)
    out.delete(name);
    out.set(name, chord.toLowerCase() === 'off' ? null : chord);
  }
  return out;
}

/** What the settings keep of the choices, in the table's order. */
export const toText = (own) =>
  SHORTCUTS.filter(([id]) => own.has(id)).map(([id]) => `${id}=${own.get(id) ?? 'off'}`).join(';');

/** The chord each shortcut answers to now ('' for none): a player's choice takes a chord
 * before a default does; whoever comes second for one is left without a key. */
export function resolved(own) {
  const out = new Map(SHORTCUTS.map(([id]) => [id, '']));
  const used = new Set();
  const give = (id, chord) => {
    if (!chord || used.has(chord.toLowerCase())) return;
    used.add(chord.toLowerCase());
    out.set(id, chord);
  };
  for (const [id, chord] of own) give(id, chord);
  for (const [id, , chord] of SHORTCUTS) if (!own.has(id)) give(id, chord);
  return out;
}

/** The choices with `id` on `chord` ('' switches it off). Another shortcut the player had put
 * on that chord gives it up, so that the key just pressed is the one that works. */
export function withChord(own, id, chord) {
  const next = new Map(own);
  if (chord) for (const [other, theirs] of own) if (theirs?.toLowerCase() === chord.toLowerCase()) next.set(other, null);
  next.set(id, chord || null);
  return next;
}
