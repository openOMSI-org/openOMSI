// What the Settings page shows: per tab its two columns, per column its rows, in the order
// the game's own launcher window had them (it is gone). The English labels are the
// translation keys, so they stay word for word as they were.
//
// A row is one of:
//   { type: 'select', key, label, options, raw?, help?, recheckUpdates? }   options: [value, label] pairs, or (s, boot) => pairs
//     (`choices`: more pairs from the `setting_choices` command, shown as they are)
//   { type: 'toggle', key, label, help? }
//   { type: 'text', key, label, placeholder?, check? }   check: the command that gives the text as it is kept
//   { type: 'slider', key, label, min, max, step, def, format, store?, also? }
//   { type: 'section', title }        { type: 'note', text }
//   { type: 'button', label, icon, kind?, patch?: (s) => patch, controls?: tab }
//   { type: 'custom', id }            drawn by the page (presets, profiles, language ...)
// and any of them may carry `when: (s, platform) => bool`.
// A slider's `key` may be a function of the settings; `store` rounds the value as the game
// expects it; `also` is saved alongside.

import { t } from '../i18n.js';

// --- value formats ---------------------------------------------------------------------

const pct = (v) => `${(v * 100).toFixed(0)}%`;
const deg = (v) => `${v.toFixed(0)}°`;
const mm = (v) => `${v.toFixed(0)} mm`;
const signed = (n, unit) => {
  const r = Math.round(n);
  return `${r >= 0 ? '+' : ''}${r}${unit}`;
};
/** 100 % reads "OMSI": the game's own response. */
const omsiPct = (v) => (Math.abs(v - 1) < 0.01 ? t('OMSI') : pct(v));
const offMs = (v) => (v <= 0 ? t('Off') : `${v.toFixed(0)} ms`);
const offPct100 = (v) => (v <= 0 ? t('Off') : `${v.toFixed(0)}%`);

// --- how a value is kept ----------------------------------------------------------------

const r2 = (v) => Math.round(v * 100) / 100;
const r1 = (v) => Math.round(v * 10) / 10;
const round = (v) => Math.round(v);
/** To the nearest `step`, without the float's tail (0.30000000000000004). */
const snap = (step) => (v) => Number((Math.round(v / step) * step).toFixed(4));

// --- conditions -------------------------------------------------------------------------

// (a file of the days of Enhanced+ names it as a mode: Enhanced with Real-Time Ray Tracing)
const mode = (s) => (s.graphics === 'enhanced_plus' ? 'enhanced' : s.graphics || 'vanilla_plus');
const classic = (s) => mode(s) === 'vanilla';
const enhanced = (s) => mode(s) === 'enhanced';
const traced = (s) => enhanced(s) && (!!s.ray_tracing || s.graphics === 'enhanced_plus');
const mobile = (s, p) => p === 'android' || p === 'ios';
const android = (s, p) => p === 'android';
const windows = (s, p) => p === 'windows';
const tripleOn = (s) => !!s.triple_screen;
const vrOn = (s, p) => windows(s, p) && !!s.vr;
// (what `Settings::temporal_upscaling` tells: DLSS, FSR 3 or MetalFX take the place of the anti-aliasing and the render scale)
// (the upscalers `temporal_upscalers` may name, as `omsi_cfg::upscaler_files::label` calls them)
const TEMPORAL_LABELS = { dlss: 'NVIDIA DLSS (experimental)', fsr4: 'AMD FSR 4 (experimental)', fsr3: 'AMD FSR 3 (experimental)', metalfx: 'Apple MetalFX (experimental)' };
const temporalOn = (s, p) => (s.temporal_upscalers || []).includes(s.upscaler) && !tripleOn(s) && !vrOn(s, p);
// (what `omsi_cfg::upscaler_files::frame_generation_choices` tells: AMD FSR 3 and NVIDIA DLSS on
// Windows, on DirectX 12 with the vendor's DLLs beside the game, NVIDIA's only with DLSS upscaling;
// Apple MetalFX on a Mac, with MetalFX upscaling)
const generationChoices = (s) => s.frame_generation_choices || [];
const generationOptions = (s) => [
  ['off', 'Off'],
  ...(generationChoices(s).includes('fsr3') ? [['fsr3', 'AMD FSR 3']] : []),
  ...(s.upscaler === 'dlss' ? [['dlss2x', 'NVIDIA DLSS 2x'], ['dlss3x', 'NVIDIA DLSS 3x (RTX 50)'], ['dlss4x', 'NVIDIA DLSS 4x (RTX 50)']].filter((o) => generationChoices(s).includes(o[0])) : []),
  ...(generationChoices(s).includes('metalfx') && s.upscaler === 'metalfx' ? [['metalfx', TEMPORAL_LABELS.metalfx]] : []),
];
const generationOffered = (s, p) => temporalOn(s, p) && generationOptions(s).length > 1 && !(windows(s, p) && s.graphics_api === 'vulkan');

/** The window sizes the settings offer (`resolution`). */
export const RESOLUTIONS = [
  ['auto', 'Automatic'], ['1280x720', '1280 x 720'], ['1280x800', '1280 x 800 (Steam Deck)'], ['1366x768', '1366 x 768'],
  ['1600x900', '1600 x 900'], ['1920x1080', '1920 x 1080'], ['1920x1200', '1920 x 1200'], ['2560x1440', '2560 x 1440'],
  ['3440x1440', '3440 x 1440 (21:9)'], ['3840x2160', '3840 x 2160'], ['5120x1440', '5120 x 1440 (32:9)'],
];

/** The video memory's choices: all the game holds on the graphics card (textures, meshes,
 * render targets). "Automatic" is nine tenths of the card's own memory and the driver's
 * budget, which the launcher does not know. */
const videoMemory = [
  ['0', 'Automatic'],
  ['1000', '1 GB'], ['1500', '1.5 GB'], ['2000', '2 GB'], ['3000', '3 GB'], ['4000', '4 GB'], ['6000', '6 GB'], ['8000', '8 GB'], ['12000', '12 GB'], ['16000', '16 GB'],
];

/** The pedals' response: softer below 1, stronger above. */
const pedal = (v) => (Math.abs(v - 1) < 0.01 ? t('Normal') : v < 1 ? `${t('Softer')} x${v.toFixed(2)}` : `${t('Stronger')} x${v.toFixed(2)}`);
const vibration = (v) => (v < 0.01 ? t('Off') : Math.abs(v - 1) < 0.01 ? t('Normal') : pct(v));

const headTrackingKeys = ['head_tracking_yaw_sens', 'head_tracking_pitch_sens', 'head_tracking_roll_sens', 'head_tracking_x_sens', 'head_tracking_y_sens', 'head_tracking_z_sens'];
const headTrackingInverts = ['head_tracking_invert_yaw', 'head_tracking_invert_pitch', 'head_tracking_invert_roll', 'head_tracking_invert_x', 'head_tracking_invert_y', 'head_tracking_invert_z'];
const trackSlider = (key, label) => ({ type: 'slider', key, label, min: 0, max: 100, step: 1, def: 100, format: offPct100, store: (v) => Math.min(100, Math.max(0, Math.round(v))) });

// --- the tabs ---------------------------------------------------------------------------

const graphics = {
  id: 'graphics',
  label: 'Graphics',
  cols: [
    {
      title: 'Graphics',
      rows: [
        // the mode first, then the quality presets for it: they set most of what follows
        { type: 'select', key: 'graphics', label: 'Graphics', options: [['vanilla', 'Vanilla (as OMSI 2)'], ['vanilla_plus', 'Vanilla+'], ['enhanced', 'Enhanced']] },
        { type: 'toggle', key: 'ray_tracing', label: 'Real-Time Ray Tracing', help: 'Enhanced: the sun\'s shadows (when Sun shadows is on), the ambient occlusion and the reflections traced with hardware ray queries, where the card has them; the heaviest option (takes effect when the game starts the next time)', heavy: (v) => !!v, when: enhanced },
        { type: 'toggle', key: 'rt_gi', label: 'Ray-traced global illumination (experimental)', help: 'With Real-Time Ray Tracing: the light the surfaces round a point send back to it - a sunlit road brightening a wall, a red bus tinting the pavement, the light through the windows filling the saloon; traced at half size and gathered over a few frames, so it can lag or shimmer in motion', heavy: (v) => !!v, when: traced },
        { type: 'custom', id: 'preset' },
        { type: 'custom', id: 'optimise' },
        { type: 'select', key: 'msaa', label: 'Anti-aliasing', options: [['1', 'Off'], ['2', '2x MSAA'], ['4', '4x MSAA'], ['8', '8x MSAA']], heavy: (v, s) => v === '8' && !traced(s), when: (s, p) => !temporalOn(s, p) },
        { type: 'select', key: 'upscaler', label: 'Upscaling', unknown: 'default', options: (s) => [['default', 'Standard (Catmull-Rom)'], ['fsr1', 'AMD FSR 1'], ...(s.temporal_upscalers || []).filter((u) => TEMPORAL_LABELS[u]).map((u) => [u, TEMPORAL_LABELS[u]])], help: (s) => (!(s.temporal_upscalers || []).length ? 'Standard Catmull-Rom or AMD FSR 1; changes show at once' : (s.temporal_upscalers || []).includes('metalfx') ? 'Standard Catmull-Rom or AMD FSR 1 change at once; Apple MetalFX takes the place of the anti-aliasing and the render scale, from the next start' : 'Standard Catmull-Rom or AMD FSR 1 change at once; NVIDIA DLSS or AMD FSR 3 / 4 take the place of the anti-aliasing and the render scale, on DirectX 12 or Vulkan, from the next start. FSR 4 looks better, FSR 3 is faster') },
        { type: 'custom', id: 'nvidia_dlss_install', when: (s, p) => windows(s, p) },
        { type: 'select', key: 'upscale_quality', label: 'Upscaling quality', options: [['native', 'Native'], ['quality', 'Quality'], ['balanced', 'Balanced'], ['performance', 'Performance'], ['ultra_performance', 'Ultra performance']], help: "Native keeps the window's resolution and only smooths the edges; the lower the quality, the smaller the picture is drawn and the higher the frame rate", when: (s, p) => temporalOn(s, p) },
        { type: 'select', key: 'frame_generation', label: 'Frame generation', unknown: 'off', options: generationOptions, help: (s) => (generationChoices(s).includes('metalfx') ? "Shows a generated frame between every two drawn ones: smoother motion for a little more input lag. Needs Apple MetalFX upscaling and works best from 30 drawn frames a second; with V-sync the game draws half the display's rate" : "AMD FSR 3 (any card) or NVIDIA DLSS (with DLSS upscaling; 3x and 4x on an RTX 50) adds generated frames between the drawn ones: smoother motion, slightly more input lag; DirectX 12 only"), when: generationOffered },
        { type: 'select', key: 'fsr_quality', label: 'FSR quality', options: [['ultra', 'Ultra Quality (77%)'], ['quality', 'Quality (67%)'], ['balanced', 'Balanced (59%)'], ['performance', 'Performance (50%)'], ['auto', 'Automatic (keeps the frame rate)'], ['custom', 'Use render scale']], when: (s) => s.upscaler === 'fsr1' },
        { type: 'slider', key: 'fsr_sharpness', label: 'FSR sharpness', help: 'RCAS sharpening strength', min: 0, max: 1, step: 0.05, def: 0.8, store: snap(0.05), format: pct, when: (s) => s.upscaler === 'fsr1' },
        { type: 'slider', key: 'dlss_sharpness', label: 'DLSS sharpness', help: 'How much the picture is sharpened after DLSS; 25 % as before', min: 0, max: 1, step: 0.05, def: 0.25, store: snap(0.05), format: pct, when: (s) => s.upscaler === 'dlss' },
        { type: 'select', key: 'render_scale', label: 'Render scale', options: [['auto', 'Auto'], ['2', '200%'], ['1.5', '150%'], ['1', '100%'], ['0.85', '85%'], ['0.75', '75%'], ['0.67', '67%'], ['0.5', '50%']], when: (s, p) => !mobile(s, p) && !temporalOn(s, p) },
        { type: 'select', key: 'render_scale', label: 'Render scale', options: [['auto', 'Auto'], ['1', '100%'], ['0.85', '85%'], ['0.75', '75%'], ['0.67', '67%'], ['0.5', '50%']], when: (s, p) => mobile(s, p) && !temporalOn(s, p) },
        { type: 'select', key: 'anisotropy', label: 'Anisotropic', options: [['1', 'Off'], ['2', '2x'], ['4', '4x'], ['8', '8x'], ['16', '16x']] },
        // Vanilla starts as OMSI 2 draws it: sun shadows, ambient occlusion and detail grain off
        { type: 'select', key: 'shadow_size', label: 'Shadow map', options: [['256', '256'], ['512', '512'], ['1024', '1024'], ['2048', '2048'], ['4096', '4096']], when: (s) => !!s.shadows },
        // (with Real-Time Ray Tracing the shadows, occlusion and reflections are traced; only the sun's shadows stay a choice)
        { type: 'toggle', key: 'ssao', label: 'Ambient occlusion', when: (s) => !classic(s) && !traced(s) },
        { type: 'toggle', key: 'ssao_cheap', label: 'Lightweight ambient occlusion (SSAO)', def: false, help: 'Takes effect when the game starts the next time', when: (s) => !classic(s) && !traced(s) && !!s.ssao },
        { type: 'toggle', key: 'shadows', label: 'Sun shadows', help: "All graphics modes: the sun's shadows, drawn or ray-traced; independent of the quality preset" },
        { type: 'select', key: 'shadow_casters', label: 'Shadows cast by', options: [['all', 'Every solid mesh'], ['omsi', '[shadow] meshes, as OMSI']], when: (s) => !!s.shadows },
        { type: 'select', key: 'shadow_distance', label: 'Shadow distance', help: 'How far cars, trees and smaller things cast shadows: Normal 140 m, Far and Farthest up to 700 m (coarser there, and a little slower)', options: [['normal', 'Normal'], ['far', 'Far'], ['farthest', 'Farthest']], def: 'normal', when: (s) => !!s.shadows },
        { type: 'toggle', key: 'detail_textures', label: 'Detail texturing up close', when: (s) => !classic(s) },
        { type: 'toggle', key: 'ground_bump', label: 'Ground bump from texture', help: 'Enhanced: terrain with no normal map gets fine relief from its own texture, so a low sun catches the grit in soil and the blades in grass', def: false, when: enhanced },
        { type: 'slider', key: 'colour_grade', label: 'Colour grading', help: 'Enhanced: strength of the automatic colour filter; 0% turns it off', min: 0, max: 1, step: 0.05, def: 1, format: pct, store: snap(0.05), when: enhanced },
        { type: 'slider', key: 'colour_saturation', label: 'Colour saturation', help: 'Enhanced: colour intensity; 100% keeps the original saturation', min: 0, max: 2, step: 0.05, def: 1, format: pct, store: snap(0.05), when: enhanced },
        { type: 'slider', key: 'colour_contrast', label: 'Colour contrast', help: 'Enhanced: tone curve contrast; 100% keeps the original contrast', min: 0.5, max: 1.5, step: 0.05, def: 1, format: pct, store: snap(0.05), when: enhanced },
        { type: 'slider', key: 'tone_mapping', label: 'Tone mapping', help: 'Enhanced: choose the curve used to display bright light', min: 0, max: 3, step: 1, def: 0, format: (v) => t(['Default', 'Natural', 'AgX', 'PBR Neutral'][Math.round(v)] || 'Default'), store: snap(1), when: enhanced },
        { type: 'slider', key: 'brightness', label: 'Brightness', help: 'All graphics modes: how bright the world\'s light is, whatever the map and the weather; 100 % keeps the original look', min: 0, max: 2, step: 0.05, def: 1, format: pct, store: snap(0.05) },
        { type: 'slider', key: 'night_brightness', label: 'Night brightness', min: 0, max: 3, step: 0.25, def: 0, format: (v) => (v < 0.01 ? t('Off') : `+${v.toFixed(2)}`), store: snap(0.25), when: enhanced },
        { type: 'slider', key: 'nightmap_glow', label: 'Nightmap glow', help: 'Enhanced graphics: how strongly nightmap-lit surfaces glow and blur in the main view; 0 keeps the original look, not LED glow or light maps', min: 0, max: 4, step: 0.25, def: 0, format: (v) => (v < 0.01 ? t('Off') : v.toFixed(2)), store: snap(0.25), when: enhanced },
        { type: 'slider', key: 'led_glow', label: 'LED glow', min: 0, max: 15, step: 1, def: 6, format: (v) => (v < 0.5 ? t('Off') : String(Math.trunc(v))), store: round, when: enhanced },
        { type: 'slider', key: 'led_mips', label: 'LED mip strength', min: 0, max: 4, step: 0.05, def: 1.3, format: (v) => (v < 0.005 ? t('Off') : v.toFixed(2)), store: snap(0.05), when: enhanced },
        // (the `[isshadow]` blob under a vehicle is drawn in every mode, the vanilla one included)
        { type: 'toggle', key: 'shadow_blobs', label: "OMSI's shadow meshes (under vehicles)" },
        { type: 'slider', key: 'reflections', label: 'Reflective objects reflect', min: 0, max: 1, step: 0.05, def: 1, format: (v) => (v < 0.005 ? t('Off') : pct(v)), store: snap(0.05), when: (s) => !traced(s) },
        { type: 'slider', key: 'road_glare', label: 'Road glare', help: 'Enhanced: highlights of the sun, the headlights and the street lamps on roads and ground; 100% keeps the original appearance.', min: 0, max: 2, step: 0.05, def: 1, format: pct, store: snap(0.05), when: enhanced },
        { type: 'slider', key: 'traffic_headlights', label: 'Traffic headlight brightness', help: 'All graphics modes: other vehicles\' white headlamp glow and beam illumination on the road; does not change the player bus or street lamps.', min: 0, max: 2, step: 0.05, def: 1, format: pct, store: snap(0.05) },
        { type: 'toggle', key: 'clouds', label: 'Clouds' },
        // (only the enhanced modes march volumetric clouds; the vanilla ones are a texture)
        { type: 'select', key: 'cloud_quality', label: 'Cloud quality', options: [['high', 'High'], ['low', 'Low']], when: (s) => enhanced(s) && s.clouds !== false },
        // (the Enhanced picture's own: the ray-traced one has its own occlusion; Auto turns it off on a small or shared chip)
        { type: 'select', key: 'street_light', label: 'Street light', options: [['auto', 'Auto'], ['on', 'On'], ['off', 'Off']], when: (s) => enhanced(s) && !traced(s) },
        // (the Enhanced picture's light: what casts shadows, the clouds' shadow over the land, the glare of lights)
        { type: 'select', key: 'light_shadows', label: 'Light has shadows', options: [['off', 'Off'], ['street', 'Street lamps and vehicles'], ['all', 'Every light']], help: 'With Enhanced graphics: which lights cast shadows, the street lamps and headlamps or every light. The more lights, the more work for the graphics card', when: enhanced },
        { type: 'toggle', key: 'cloud_shadows', label: 'Cloud shadows and light shafts', help: 'Enhanced: the clouds\' shadow moving over the land and the sun\'s shafts through the gaps of a broken sky', when: enhanced },
        { type: 'toggle', key: 'light_glow', label: 'Glow of lights', help: 'Enhanced: the glare round bright lights and the lamps\' halo in the night air', when: enhanced },
        { type: 'toggle', key: 'volumetric_fog', label: 'Volumetric fog', help: 'Enhanced: fog you can see the light in - the sun\'s shafts, drifting banks of mist, the clouds\' shadows in the air', when: enhanced },
        { type: 'select', key: 'rain_quality', label: 'Rain quality', options: [['high', 'High'], ['medium', 'Medium'], ['low', 'Low']] },
        { type: 'toggle', key: 'tyre_dust', label: 'Tyre dust', help: 'Off by default, as in OMSI 2; on, wheels on dirt, grass or gravel throw dry dust when the road is dry and the rain quality is above Low' },
        { type: 'select', key: 'vehicle_smoke', label: 'Vehicle smoke', options: [['all', 'All vehicles'], ['player', 'Player only'], ['off', 'Off']], help: 'Controls the vehicles\' smoke particles, not scenery effects or glowing particles.' },
        // (the wet roads' reflections need the reflection maps on)
        // (the same setting, named for what Enhanced makes of it)
        { type: 'select', key: 'puddles', label: 'Puddles', options: [['high', 'High'], ['low', 'Low'], ['off', 'Off']], when: (s) => !enhanced(s) && Number(s.reflections ?? 1) > 0.005 },
        { type: 'select', key: 'puddles', label: 'Real-Time Reflections', options: [['high', 'High'], ['low', 'Low'], ['off', 'Off']], when: (s) => enhanced(s) && (traced(s) || Number(s.reflections ?? 1) > 0.005) },
        { type: 'toggle', key: 'window_frost', label: 'Frosted windows', help: 'In freezing weather the bus\'s panes grow a white film where the rain drops would be; a warm cabin and the defroster clear it again' },
        { type: 'toggle', key: 'rain_lights', label: 'Lights on in a downpour', help: "By day in a heavy rain some of the houses' windows are lit, as it gets dark enough to switch the light on" },
        { type: 'toggle', key: 'windy_trees', label: 'Windy trees' },
        { type: 'toggle', key: 'stars_twinkle', label: 'Twinkling stars', help: 'On clear dark nights the stars twinkle and now and then a shooting star crosses the sky (Enhanced graphics)' },
        { type: 'toggle', key: 'sun_glow', label: 'Sun glow', help: 'Vanilla and Vanilla+: the glow and the star round the sun while it is in sight, as in OMSI 2', when: (s) => !enhanced(s) },
        { type: 'toggle', key: 'driving_motion_blur', label: 'Driving motion blur', help: 'All graphics modes: the view streaks away from the centre as the player bus gains speed, with the HUD left sharp' },
        { type: 'slider', key: 'driving_motion_blur_intensity', label: 'Driving motion blur strength', min: 0, max: 1, step: 0.05, def: 0.5, format: pct, store: snap(0.05), when: (s) => !!s.driving_motion_blur },
        { type: 'toggle', key: 'detailed_trees', label: 'Detailed trees', help: 'Close up, the trees\' leaf pictures no longer show as streaks seen from the side, and their crowns get shade; costs a little graphics time' },
        // (the snow built up on the roads and the vehicles' roofs; the classic picture shows the season's snow only)
        { type: 'toggle', key: 'procedural_dirt', label: 'Road dirt on the vehicles', help: 'The vehicles gather road dirt where it lands - spray behind the wheels and on the lower sides on wet roads, film on the back, dust when dry, slush in winter - and the rain washes it; off: the bus\'s own dirt, as in OMSI 2' },
        { type: 'toggle', key: 'road_snow', label: 'Built-up snow on roads and roofs', help: 'While it snows, snow builds up on the roads and on the vehicles\' roofs, with ruts and tyre tracks, and thaws again; off: the weather\'s own snow on road, as in OMSI 2', when: (s) => !classic(s) },
      ],
    },
    {
      title: 'Display',
      rows: [
        { type: 'toggle', key: 'fullscreen', label: 'Fullscreen', when: (s, p) => !mobile(s, p) },
        { type: 'select', key: 'fullscreen_resolution', label: 'Fullscreen resolution', options: RESOLUTIONS, help: 'Draws the 3D view at this size and scales it to the screen without changing the display resolution; applies at once', when: (s, p) => p === 'macos' },
        { type: 'select', key: 'resolution', label: 'Window size', options: RESOLUTIONS, when: (s, p) => !mobile(s, p) },
        { type: 'toggle', key: 'hud_safe_area', label: '16:9 HUD safe area', help: 'Centre the interface in a 16:9 area in very wide windows; off: OMSI 2\'s interface, anchored to the window edges', when: (s, p) => !mobile(s, p) },
        { type: 'toggle', key: 'vsync', label: 'V-sync' },
        { type: 'toggle', key: 'sim_thread', label: 'Simulation on its own thread' },
        { type: 'select', key: 'max_fps', label: 'Frame limit', options: [['0', 'Screen refresh rate'], ['30', '30 fps'], ['45', '45 fps'], ['60', '60 fps'], ['120', '120 fps'], ['144', '144 fps'], ['1000', 'Unlimited']] },
        { type: 'select', key: 'min_fps', label: 'Minimum frame rate', help: 'Below it, the game lowers the costly graphics for the drive, then raises them again when there is room. Your saved settings stay as they are', options: [['0', 'Off'], ['30', '30 fps'], ['45', '45 fps'], ['50', '50 fps'], ['60', '60 fps']] },
        { type: 'toggle', key: 'auto_lighten', label: 'Lighten the picture when the card is slow', help: 'On, a card that cannot keep up even at the smallest render scale gets ambient occlusion and frame generation turned off for the drive. Off, your graphics settings stay as set, however low the frame rate' },
        { type: 'toggle', key: 'software_cursor', label: 'Draw the mouse cursor in the game', help: 'For a G-SYNC screen that stutters when the mouse moves: the game draws its own arrow and Windows is never asked to move the hardware cursor', when: (s, p) => !mobile(s, p) },
        // (a Mac has Metal only; ANGLE is Windows' path for a chip with none of the others)
        { type: 'select', key: 'graphics_api', label: 'Graphics API', options: [['auto', 'Automatic'], ['vulkan', 'Vulkan'], ['dx12', 'DirectX 12'], ['gl', 'OpenGL'], ['angle', 'DirectX 11 (through ANGLE)']], when: windows },
        { type: 'select', key: 'graphics_api', label: 'Graphics API', options: [['auto', 'Automatic'], ['vulkan', 'Vulkan'], ['gl', 'OpenGL']], when: (s, p) => p !== 'windows' && p !== 'macos' },
        { type: 'section', title: 'World & memory' },
        { type: 'select', key: 'view_distance', label: 'View distance', options: [['auto', 'Default (1200 m)'], ['300', '300 m'], ['600', '600 m'], ['900', '900 m'], ['1200', '1200 m'], ['1500', '1500 m'], ['2000', '2000 m'], ['2500', '2500 m']], heavy: (v) => Number(v) >= 2000 },
        { type: 'select', key: 'max_obj_dist', label: 'Object distance', options: [['auto', 'Automatic'], ['300', '300 m'], ['500', '500 m'], ['750', '750 m'], ['900', '900 m'], ['1500', '1500 m'], ['3000', '3000 m']], heavy: (v) => Number(v) >= 1500 },
        { type: 'select', key: 'min_obj_size', label: 'Small objects', options: [['0.005', 'All'], ['0.013', 'Normal'], ['0.02', 'Fewer (faster)'], ['0.03', 'Few (fastest)']] },
        { type: 'select', key: 'object_complexity', label: 'Object complexity', help: 'Fewer decorative objects for slower PCs, as in OMSI 2: leaves out what the map and the objects mark as less important. Roads, stops and signals always stay. From the next start', options: [['3', 'All'], ['2', 'Normal'], ['1', 'Fewer (faster)'], ['0', 'Few (fastest)']] },
        { type: 'select', key: 'mirror_size', label: 'Mirrors', options: [['0', 'Off'], ['128', 'Low (128)'], ['256', 'Normal (256)'], ['512', 'High (512)'], ['1024', 'Very high (1024)']] },
        { type: 'select', key: 'mirror_refresh', label: 'Bus mirror refresh', options: [['off', 'None (frozen picture)'], ['eco', 'Economical'], ['full', 'Full'], ['every', 'Every frame (smoothest)']], heavy: (v, s) => v === 'every' && String(s.mirror_size) !== '0' },
        { type: 'select', key: 'light_mode', label: 'Light mode for slower phones', options: [['auto', 'Auto'], ['on', 'On'], ['off', 'Off']], when: mobile },
        { type: 'select', key: 'mirror_quality', label: 'Mirror quality', options: [['standard', 'Standard'], ['enhanced', 'As the picture (Enhanced)']], when: enhanced },
        { type: 'toggle', key: 'mirror_hud_every_frame', label: 'Mirror panels every frame' },
        { type: 'toggle', key: 'mirror_hud_blinkers', label: 'Mirror panels with the indicators', help: 'The mirror panels in the cab (Ctrl+M) appear only while an indicator flashes: the left one shows the left mirror, the right one the right mirror, the hazard lights all of them' },
        { type: 'toggle', key: 'mirror_shadows', label: 'Shadows in the mirrors' },
        { type: 'toggle', key: 'mirror_particles', label: 'Smoke and spray in the mirrors' },
        { type: 'select', key: 'video_memory', label: 'Video memory', options: videoMemory, help: 'Everything the game keeps on the graphics card: textures, models and the picture itself. Automatic is nine tenths of the card.' },
        { type: 'toggle', key: 'force_minimum_loading', label: 'Force minimum loading (9 tiles)', help: 'On: only the tile you are on and its eight neighbours stay loaded (OMSI 2 with 1 neighbouring tile), whatever the view distance says. The least memory and loading work possible, at the cost of seeing the edge of the loaded area sooner. Off: as many neighbouring tiles as the view distance asks for, adapting to the frame rate and video memory.' },
        { type: 'toggle', key: 'texture_vram_saver', label: 'Lower texture quality to save video memory', help: 'On: when the graphics card runs short of memory, textures are made blurrier to make room. Turning it on can avoid running out of video memory on small graphics cards, at the cost of blurry textures. Off: textures near you always keep their full quality; only those far away are made smaller when the card is full.' },
        { type: 'toggle', key: 'texture_compression', label: 'Compress textures on loading' },
        // (off: block formats decoded on loading, for a driver that mishandles them)
        { type: 'toggle', key: 'gpu_texture_compression', label: 'GPU texture compression (BC/ASTC/ETC2)' },
        { type: 'section', title: 'Profiles' },
        { type: 'custom', id: 'profiles' },
      ],
    },
  ],
};

const driving = {
  id: 'driving',
  label: 'Driving',
  cols: [
    {
      title: 'Keyboard & mouse',
      rows: [
        { type: 'section', title: 'Touch controls', when: mobile },
        { type: 'select', key: 'touch_door_mode', label: 'Door buttons', options: [['standard', 'Standard (physical doors)'], ['direct', 'Direct OMSI triggers']], when: mobile },
        { type: 'slider', key: 'touch_pedal_length', label: 'Pedal length', min: 0.8, max: 1.6, step: 0.05, def: 1, format: pct, store: r2, when: mobile },
        { type: 'slider', key: 'touch_pedal_deadzone', label: 'Pedal rest zone (a finger at the foot presses nothing)', min: 0, max: 0.4, step: 0.01, def: 0.15, format: pct, store: r2, when: mobile },
        { type: 'toggle', key: 'touch_classic_wheel', label: 'Older screen wheel', help: 'The wheel drawn as before, with the horn as a button beside it', when: mobile },
        { type: 'toggle', key: 'touch_classic_pedals', label: 'Older screen pedals', help: 'The pedals drawn as before', when: mobile },
        { type: 'toggle', key: 'touch_on_foot_hud', label: 'Keep vehicle controls while walking', when: android },
        { type: 'toggle', key: 'touch_steer_calm', label: 'Calmer screen wheel at speed', help: 'The screen wheel and tilt steering turn the bus less the faster it goes', when: mobile },
        { type: 'toggle', key: 'touch_hide_with_pad', label: 'Hide the touch controls while a gamepad is used', help: 'Touch the screen to bring them back', when: mobile },
        { type: 'select', key: 'touch_camera_mode', label: 'Mobile camera', options: [['both', 'Drag and arrows'], ['drag', 'Drag to turn the mobile camera'], ['arrows', 'Mobile camera arrows']], when: mobile },
        { type: 'toggle', key: 'touch_camera_return', label: 'Return camera when releasing an arrow', when: (s, p) => mobile(s, p) && s.touch_camera_mode !== 'drag' },
        { type: 'section', title: 'Keyboard & mouse', when: mobile },
        { type: 'select', key: 'drive_keys', label: 'Driving keys', options: [['omsi', 'Custom controls (Controls page)'], ['simple', 'W A S D + arrows'], ['wasd', 'W A S D only'], ['arrows', 'Arrow keys only']] },
        { type: 'toggle', key: 'steering_linear', label: "Steering linearity (keys at OMSI's steady pace)" },
        { type: 'toggle', key: 'old_steering', label: 'Old Steering (the wheel stays, turn it back yourself)' },
        { type: 'toggle', key: 'red_steer_spd', label: "Dynamic steering (slower keys at speed, OMSI's redSteerSpd)" },
        { type: 'slider', key: 'mouse_sens', label: 'Mouse steering sensitivity (O)', min: 0.1, max: 3, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'slider', key: 'mouse_pedal_strength', label: 'Mouse pedal strength', min: 0.5, max: 2, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'toggle', key: 'mouse_smooth', label: 'Smooth mouse steering (off: the wheel follows the cursor at once, as in OMSI)' },
        { type: 'toggle', key: 'mouse_pedals', label: 'The mouse works the pedals', help: 'Up the throttle, down the brake, as in OMSI; off: the mouse only steers, the pedals stay on the keys' },
        { type: 'toggle', key: 'mouse_hold', label: "Hold the cursor while the mouse steers (off: the system's crosshair, kept inside the window whose edges are the lock; Windows, Linux)" },
        { type: 'toggle', key: 'mouse_right_off', label: 'A right click ends the mouse steering (as in OMSI)' },
        { type: 'toggle', key: 'blinker_cancel', label: "Indicators cancel themselves (as the bus's script does)" },
        { type: 'toggle', key: 'brake_hold', label: 'The keyboard brake stays on until the throttle (as in OMSI)' },
        { type: 'slider', key: 'key_pedal_speed', label: 'Pedal keys speed (100 % = OMSI)', min: 0.25, max: 2, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'toggle', key: 'auto_clutch', label: 'Automatic clutch (manual gearboxes)' },
        { type: 'toggle', key: 'auto_shift', label: 'Automated manual gearbox (shifts a manual gearbox for you by the engine speed)' },
        { type: 'button', label: 'Change the keys', icon: 'keyboard', controls: 0 },
      ],
    },
    {
      title: 'Game controllers',
      rows: [
        { type: 'button', label: 'Set up a wheel or pedals', icon: 'gamepad', controls: 1 },
        { type: 'section', title: 'Wheel and pedals' },
        // the wheel's own rotation, and how much of it is the bus's full lock (a real bus:
        // about two and a half turns)
        { type: 'slider', key: 'wheel_range', label: 'Wheel rotation', min: 180, max: 1800, step: 30, def: 900, format: deg, store: round },
        { type: 'slider', key: 'wheel_lock', label: 'Full lock at', min: 0, max: 1800, step: 30, def: 0, format: (v) => (v < 1 ? t('OMSI') : v < 45 ? '1:1' : deg(v)), store: (v) => (v < 1 ? 0 : v < 45 ? 1 : Math.round(v)) },
        // how far the cab's own steering wheel model turns (0: as the bus's animation)
        { type: 'slider', key: 'cab_wheel_rotation', label: 'Cab wheel rotation', min: 0, max: 1800, step: 30, def: 0, format: (v) => (v < 90 ? t('Automatic') : deg(v)), store: (v) => (v < 90 ? 0 : Math.round(v)), help: "How far the steering wheel in the cab turns, lock to lock. Automatic = as the bus's own model; set it to your wheel's rotation so both turn alike. Some mod buses animate their wheel from a script of their own and keep their own rotation." },
        { type: 'slider', key: 'pedal_throttle', label: 'Throttle pedal strength', min: 0.5, max: 2, step: 0.05, def: 1, format: pedal, store: r2 },
        { type: 'slider', key: 'pedal_brake', label: 'Brake pedal strength', min: 0.5, max: 2, step: 0.05, def: 1, format: pedal, store: r2 },
        { type: 'toggle', key: 'momentary_gears', label: 'H-pattern shifter: return to neutral when the gear is released' },
        { type: 'toggle', key: 'arrows_switch_cams', label: 'Arrow keys switch the cameras with a wheel too (no glance)' },
        { type: 'toggle', key: 'arrow_look_stays', label: 'The arrows\' view stays', help: 'With a wheel and the arrows turning the head (Arrows switch the cameras off): the view stays where they leave it, as with the mouse, instead of coming back to the road', when: (s) => !s.arrows_switch_cams },
        { type: 'toggle', key: 'ctrl_background', label: 'Keep driving in the background' },
        { type: 'section', title: 'Gamepad' },
        { type: 'select', key: 'pad_type', label: 'Gamepad type', options: [['auto', 'Automatic'], ['xbox', 'Xbox'], ['ps4', 'PlayStation 4'], ['ps5', 'PlayStation 5']] },
        { type: 'toggle', key: 'pad_buttons', label: 'Default gamepad buttons (indicators, doors, views, gears, menu, pause)' },
        { type: 'slider', key: 'pad_steer_speed', label: 'Stick steering speed', min: 0.8, max: 5, step: 0.1, def: 2, format: (v) => `${v.toFixed(1)} s`, store: r1 },
        { type: 'slider', key: 'pad_steer_smooth', label: 'Stick steering smoothing', min: 0, max: 300, step: 10, def: 120, format: offMs, store: round },
        { type: 'slider', key: 'pad_deadzone', label: 'Stick dead zone', min: 0, max: 0.4, step: 0.01, def: 0.08, format: (v) => `${(v * 100).toFixed(0)} %`, store: r2 },
        { type: 'toggle', key: 'pad_steer_linear', label: 'Stick steers like a wheel (a wheel seen as a gamepad)' },
        { type: 'section', title: 'Force feedback' },
        { type: 'toggle', key: 'ff_enabled', label: 'Force feedback and vibration', help: "Off: the game sends the wheel no forces; any resistance left comes from the wheel's own driver software (for example the centre spring in Logitech G HUB)" },
        { type: 'toggle', key: 'ff_invert', label: 'Invert force feedback by default' },
        { type: 'note', text: 'Wheels with a saved direction use their own setting under Controls → Game controllers.' },
        // what the wheel feels all the time: the road's grain, the engine's buzz, and how
        // long a jolt eases away
        { type: 'slider', key: 'ff_road_vib', label: 'Road texture vibration', min: 0, max: 4, step: 0.05, def: 1, format: vibration, store: (v) => Math.round(v * 20) / 20 },
        { type: 'slider', key: 'ff_impact_vib', label: 'Impact vibration', help: 'Strength of jolts from potholes and kerbs, independent of road texture', min: 0, max: 4, step: 0.05, def: 1, format: vibration, store: (v) => Math.round(v * 20) / 20 },
        { type: 'slider', key: 'ff_engine_vib', label: 'Engine vibration', help: 'The running engine buzzes in the wheel, felt even at a standstill', min: 0, max: 4, step: 0.05, def: 1, format: vibration, store: (v) => Math.round(v * 20) / 20 },
        { type: 'slider', key: 'ff_fade', label: 'Vibration fade-out', min: 0, max: 1.5, step: 0.05, def: 0.28, format: (v) => (v < 0.01 ? t('Off') : `${Math.round(v * 1000)} ms`), store: r2 },
        { type: 'button', label: 'Reset wheel settings', icon: 'refresh', patch: () => ({ wheel_range: 900, wheel_lock: 0, cab_wheel_rotation: 0, ff_invert: false, ff_enabled: true, ff_road_vib: 1, ff_impact_vib: 1, ff_engine_vib: 1, ff_fade: 0.28 }) },
      ],
    },
  ],
};

const camera = {
  id: 'camera',
  label: 'Camera',
  cols: [
    {
      title: "Driver's view",
      rows: [
        // the driver's eye, moved from the bus's own camera
        { type: 'section', title: 'Seat position' },
        { type: 'slider', key: 'seat_y', label: 'Seat forward / back', min: -0.6, max: 0.6, step: 0.01, def: 0, format: (v) => signed(v * 100, ' cm'), store: r2 },
        { type: 'slider', key: 'seat_z', label: 'Seat up / down', min: -0.6, max: 0.6, step: 0.01, def: 0, format: (v) => signed(v * 100, ' cm'), store: r2 },
        { type: 'slider', key: 'seat_x', label: 'Seat right / left', min: -0.6, max: 0.6, step: 0.01, def: 0, format: (v) => signed(v * 100, ' cm'), store: r2 },
        { type: 'slider', key: 'seat_pitch_deg', label: 'Head pitch', min: -45, max: 45, step: 1, def: 0, format: (v) => signed(v, '°'), store: round },
        { type: 'button', label: 'Reset the seat position', icon: 'refresh', patch: () => ({ seat_x: 0, seat_y: 0, seat_z: 0, seat_pitch_deg: 0 }) },
        // (three screens have a field of view of their own, unless the headset draws)
        { type: 'slider', key: (s) => (s.triple_screen && !s.vr ? 'triple_fov_deg' : 'fov'), label: 'Field of view', min: 0, max: 120, step: 1, def: 0, format: (v) => (v < 20 ? t('Default') : deg(v)), store: (v) => (v < 20 ? 0 : Math.round(v)) },
        { type: 'slider', key: 'look_sens', label: 'Mouse look sensitivity', min: 0.1, max: 2, step: 0.05, def: 1, format: omsiPct, store: r2 },
        { type: 'toggle', key: 'right_stick_look', label: 'Right stick turns the view' },
        { type: 'slider', key: 'look_smoothing_ms', label: 'Smooth the mouse look', min: 0, max: 200, step: 10, def: 0, format: offMs, store: round },
        { type: 'section', title: 'A head at rest' },
        { type: 'slider', key: 'head_idle', label: 'Head sway at a standstill', min: 0, max: 1, step: 0.05, def: 0, format: (v) => (v <= 0 ? t('Off') : pct(v)), store: r2 },
        { type: 'slider', key: 'head_idle_pace', label: 'Sway pace', min: 0.5, max: 2, step: 0.05, def: 1, format: pct, store: r2 },
        { type: 'toggle', key: 'steer_look', label: "Driver's view turns with the steering" },
        { type: 'slider', key: 'steer_look_angle', label: 'Steering view angle', min: 0, max: 60, step: 1, def: 30, format: deg },
        { type: 'slider', key: 'steer_look_response', label: 'Steering view response', min: 0.05, max: 1, step: 0.05, def: 0.25, format: (v) => `${(v * 1000).toFixed(0)} ms` },
        { type: 'toggle', key: 'head_movement', label: 'Head moves with the bus' },
        { type: 'toggle', key: 'driverview_smooth', label: 'Camera glides between viewpoints' },
        { type: 'toggle', key: 'hands_in_cab', label: "Driver's hands in the cab view" },
        { type: 'toggle', key: 'body_in_cab', label: "Driver's body in the cab view", help: "Shows the driver's body below you in the driver's view, only the head hidden; the interior mirror then shows him without his head" },
        { type: 'slider', key: 'cab_wheel_shake', label: "Cab wheel shake", help: "How much the steering wheel in the cab shakes with the road's jolts and the bus's own shaking - what a force feedback wheel would let you feel, for steering with the mouse, the keys or a wheel without a motor", min: 0, max: 2, step: 0.1, def: 0, format: (v) => (v <= 0 ? t('Off') : pct(v)), store: r2 },
        { type: 'toggle', key: 'driver_like_omsi', label: 'Driver sits as in OMSI 2' },
        { type: 'toggle', key: 'alt_view', label: 'Right mouse button turns the view, Shift+right zooms (off: right zooms as in OMSI, the wheel button turns)' },
        { type: 'select', key: 'mirror_hud', label: 'Mirror panels on the screen', options: [['0', 'Off'], ['2', 'Left mirror'], ['1', 'Right mirror'], ['3', 'Left and right'], ['7', 'Left, right and front']] },
        { type: 'toggle', key: 'precision_zoom', label: 'Precision mouse zoom (FOV curve instead of the linear way)' },
        { type: 'slider', key: 'zoom_hold_amount', label: 'Zoom on a key', help: 'How far the view zooms while the zoom key is held (Controls: Zoom while held)', min: 0.2, max: 0.8, step: 0.05, def: 0.5, format: (v) => `${+(1 / v).toFixed(2)}x` },
        { type: 'toggle', key: 'zoom_hold_latch', label: 'Zoom key stays', help: 'One press zooms in, the next zooms out; off: only while the key is held' },
        { type: 'toggle', key: 'others_detail', label: "Draw other players' buses in less detail when far away", help: "Multiplayer: beyond 120 m, and whenever the frame rate is under 20, other players' buses keep their body but lose the driver figures and destination displays nobody reads from there; they come back in full over 26 fps" },
        { type: 'toggle', key: 'flashlight_cursor', label: 'Flashlight follows the cursor', help: 'With the cursor free (on foot, or in the cab while the mouse does not steer) the flashlight lights where it points; otherwise straight ahead' },
      ],
    },
    {
      title: 'Outside views',
      rows: [
        { type: 'toggle', key: 'camera_collision', label: 'Camera collisions (outside view)' },
        { type: 'toggle', key: 'driver', label: 'Driver at the wheel (outside views)' },
        // (drawn from the same avatars as "High quality" character models, whatever those are set to)
        { type: 'custom', id: 'driver_character', key: 'driver_character', label: "Driver's character", help: 'Who you are at the wheel and on foot, for the other players too. Always one of the high quality people, whatever the passengers are drawn as; they are downloaded once (about 250 MB)' },
        { type: 'section', title: 'Head tracking' },
        { type: 'toggle', key: 'head_tracking', label: 'Head tracking (native TrackIR / OpenTrack)' },
        // (a Tobii eye tracker read natively, Windows only; "Automatic" takes opentrack while it sends)
        { type: 'select', key: 'head_tracking_source', label: 'Head tracking with', options: [['auto', 'Automatic'], ['tobii', 'Tobii eye tracker'], ['opentrack', 'opentrack (UDP)']], when: (s) => s.head_tracking },
        { type: 'select', key: 'head_tracking_port', label: 'UDP port', help: "The port opentrack's \"UDP over network\" output sends to; change it when another program needs 4242", options: [['4242', '4242'], ['4243', '4243'], ['4244', '4244'], ['4245', '4245'], ['5000', '5000'], ['5005', '5005'], ['5550', '5550'], ['5555', '5555']], raw: true, when: (s) => s.head_tracking && s.head_tracking_source !== 'tobii' },
        { type: 'toggle', key: 'tobii_edges', label: "Look further at the screen's edges (Tobii)", when: (s) => s.head_tracking && s.head_tracking_source !== 'opentrack' },
        { type: 'slider', key: 'head_tracking_smoothing', label: 'Smoothing', help: "Steadies the view against the tracker's trembling; big turns still follow at once (0 %: it only glides between the tracker's poses). For opentrack, choose its Accela filter there", min: 0, max: 1, step: 0.05, def: 0.5, format: pct, store: snap(0.05), when: (s) => s.head_tracking && s.head_tracking_source !== 'opentrack' },
        { type: 'slider', key: 'head_tracking_dead_zone', label: 'Dead zone', help: 'Head movements smaller than this leave the view where it is, wherever you look', min: 0, max: 1, step: 0.05, def: 0.1, format: (v) => `${v.toFixed(2)}°`, store: snap(0.05), when: (s) => s.head_tracking && s.head_tracking_source !== 'opentrack' },
        // (percent per axis: 0 switches an axis off, 100 is 1:1)
        { type: 'section', title: 'Rotation' },
        trackSlider('head_tracking_yaw_sens', 'Yaw sensitivity (left / right)'),
        trackSlider('head_tracking_pitch_sens', 'Pitch sensitivity (up / down)'),
        trackSlider('head_tracking_roll_sens', 'Roll sensitivity'),
        { type: 'toggle', key: 'head_tracking_invert_yaw', label: 'Invert yaw' },
        { type: 'toggle', key: 'head_tracking_invert_pitch', label: 'Invert pitch' },
        { type: 'toggle', key: 'head_tracking_invert_roll', label: 'Invert roll' },
        { type: 'section', title: 'Position' },
        trackSlider('head_tracking_x_sens', 'X sensitivity (left / right)'),
        trackSlider('head_tracking_y_sens', 'Y sensitivity (up / down)'),
        trackSlider('head_tracking_z_sens', 'Z sensitivity (forward / back)'),
        { type: 'toggle', key: 'head_tracking_invert_x', label: 'Invert X' },
        { type: 'toggle', key: 'head_tracking_invert_y', label: 'Invert Y' },
        { type: 'toggle', key: 'head_tracking_invert_z', label: 'Invert Z' },
        // (15 %, not the 100 % a new file starts with: as the old page reset them)
        { type: 'button', label: 'Reset head-tracking axes', icon: 'refresh', patch: () => Object.fromEntries([...headTrackingKeys.map((k) => [k, 15]), ...headTrackingInverts.map((k) => [k, false])]) },
        { type: 'section', title: 'Triple screen' },
        { type: 'toggle', key: 'triple_screen', label: 'Three screen projections' },
        { type: 'toggle', key: 'triple_span', label: 'Span three monitors at startup' },
        { type: 'toggle', key: 'triple_hud_center', label: 'HUD on centre screen' },
        { type: 'note', text: 'Three equal screens in a horizontal row. OpenXR takes priority.', when: tripleOn },
        { type: 'slider', key: 'triple_width_mm', label: 'Visible width of one panel', min: 200, max: 2000, step: 10, def: 600, format: mm, when: tripleOn },
        // (a new distance gives the field of view back to the geometry)
        { type: 'slider', key: 'triple_distance_mm', label: 'Eye to centre screen', min: 200, max: 3000, step: 10, def: 650, format: mm, also: { triple_fov_deg: 0 }, when: tripleOn },
        { type: 'slider', key: 'triple_bezel_mm', label: 'Both frames at each join', min: 0, max: 100, step: 1, def: 0, format: mm, when: tripleOn },
        { type: 'slider', key: 'triple_left_angle_deg', label: 'Left screen inward angle', min: 0, max: 90, step: 1, def: 45, format: deg, when: tripleOn },
        { type: 'slider', key: 'triple_right_angle_deg', label: 'Right screen inward angle', min: 0, max: 90, step: 1, def: 45, format: deg, when: tripleOn },
        { type: 'slider', key: 'triple_eye_height_mm', label: 'Eye above screen centre', min: -500, max: 500, step: 1, def: 0, format: mm, when: tripleOn },
        // (OpenXR is built into the Windows game only)
        { type: 'section', title: 'Virtual reality', when: windows },
        { type: 'toggle', key: 'vr', label: 'Use OpenXR headset', when: windows },
        { type: 'select', key: 'vr_scale', label: 'Eye resolution', options: [['0.5', '50%'], ['0.65', '65%'], ['0.8', '80%'], ['1', '100%']], when: vrOn },
        { type: 'select', key: 'vr_head_smoothing_ms', label: 'Head tracking smoothing', options: [['0', 'Off'], ['5', '5 ms'], ['10', '10 ms'], ['20', '20 ms'], ['30', '30 ms']], when: vrOn },
        { type: 'select', key: 'vr_mirror_rate', label: 'Bus mirror refresh', options: [['0', 'Off'], ['8', '8/s'], ['16', '16/s'], ['24', '24/s'], ['32', '32/s'], ['48', '48/s'], ['60', '60/s'], ['90', '90/s'], ['120', '120/s'], ['180', '180/s'], ['240', '240/s'], ['360', '360/s'], ['-1', 'Every frame']], when: vrOn },
        { type: 'note', text: 'The rate is shared by all bus mirrors. Higher rates can reduce game FPS.', when: vrOn },
        { type: 'toggle', key: 'vr_desktop_mirror', label: 'Show headset picture on monitor', when: vrOn },
        // (the VR keys head the Controls page's game list)
        { type: 'button', label: 'Change the VR keys', icon: 'keyboard', controls: 0, when: vrOn },
      ],
    },
  ],
};

const vol = (key, label, def, when, max = 1) => ({ type: 'slider', key, label, min: 0, max, step: 0.01, def, format: pct, store: r2, ...(when ? { when } : {}) });

const sound = {
  id: 'sound',
  label: 'Sound',
  cols: [
    {
      title: 'Volume',
      rows: [
        vol('volume', 'Volume', 0.6),
        vol('vol_announce', 'Announcements', 1),
        vol('vol_own_bus', 'Own bus', 1),
        vol('vol_radio', 'Radio', 1),
        vol('vol_wet_road', 'Wet road noise', 1),
        vol('vol_passengers', 'Passengers', 1),
        vol('vol_ai', 'Traffic', 1),
        vol('vol_scenery', 'Surroundings', 1),
        vol('vol_traction', 'Traction', 1),
        { type: 'toggle', key: 'audio_headphones', label: '3D sound for headphones', help: 'On headphones each sound comes from where it is, behind you too. On loudspeakers: off. No effect with 5.1 or 7.1 output' },
        { type: 'toggle', key: 'audio_acoustics', label: 'Buildings and echoes', help: 'Buildings hide the sounds behind them, far sounds are duller, and tunnels and streets echo' },
        { type: 'toggle', key: 'audio_surround', label: "5.1 sound (five speakers)", help: "On a 5.1 system each sound comes from the speakers where it is: a door from the side it opens on, the engine from behind the cab. Two speakers only: off" },
        { type: 'toggle', key: 'doppler', label: 'Doppler effect' },
        { type: 'toggle', key: 'ambient', label: 'Ambience (places, weather, nature, town)' },
        vol('vol_ambient', 'Ambience volume', 0.8),
        { type: 'select', key: 'pax_voices', label: 'Passenger voices', options: [['all', 'Greetings and tickets'], ['tickets', 'Only the ticket asked for'], ['off', 'Silent']] },
        // voice chat in multiplayer (off until switched on; the microphone is used with a talk key held)
        { type: 'section', title: 'Voice chat in multiplayer' },
        { type: 'toggle', key: 'voice_enabled', label: 'Voice chat', help: 'Hold a talk key to speak: Nearby (V) is heard by players close to you, Radio (B) by everybody in the session. The keys are in Controls. The system asks for the microphone the first time. Nothing is recorded or stored; the microphone is used only while a talk key is held (or always, in the open mode).' },
        { type: 'select', key: 'voice_mode', label: 'Microphone', options: [['ptt', 'Push to talk'], ['open', 'Open microphone (nearby)']], when: (s) => !!s.voice_enabled },
        // (the names this computer gives its microphones)
        { type: 'select', key: 'voice_input_device', label: 'Microphone device', options: [['', 'Automatic']], choices: true, when: (s, p) => !!s.voice_enabled && !mobile(s, p) },
        { type: 'slider', key: 'voice_mic_gain', label: 'Microphone gain', min: 0, max: 4, step: 0.1, def: 1, format: pct, store: r1, when: (s) => !!s.voice_enabled },
        { type: 'slider', key: 'voice_threshold_db', label: 'Open microphone: speech threshold', min: -80, max: -10, step: 1, def: -45, format: (v) => `${v.toFixed(0)} dB`, store: round, when: (s) => !!s.voice_enabled && s.voice_mode === 'open' },
        vol('voice_volume', 'Voices: volume', 1, (s) => !!s.voice_enabled, 2),
        vol('voice_volume_nearby', 'Voices: nearby players', 1, (s) => !!s.voice_enabled, 2),
        vol('voice_volume_radio', 'Voices: radio', 1, (s) => !!s.voice_enabled, 2),
        { type: 'slider', key: 'voice_range', label: 'Nearby voice range when you host', min: 10, max: 300, step: 5, def: 75, format: (v) => `${v.toFixed(0)} m`, store: round, when: (s) => !!s.voice_enabled },
        { type: 'toggle', key: 'voice_talker_list', label: 'Show who is talking', when: (s) => !!s.voice_enabled },
        { type: 'toggle', key: 'voice_all_off', label: "Everybody else's voice chat off", help: 'Single players are muted in the pause menu, under Players.', when: (s) => !!s.voice_enabled },
      ],
    },
    {
      title: 'Radio stations',
      rows: [
        // MileZero: the station's own card over the navigator, with its own volume
        { type: 'toggle', key: 'milezero', label: 'MileZero integration', help: 'The MileZero radio over the navigator: what plays, a play button (paused until you press it), song requests; the stream quality follows your connection' },
        vol('milezero_volume', 'MileZero volume', 0.8, (s) => !!s.milezero),
        // everything else: the bus's own radio with the player's own stations
        { type: 'section', title: 'Not your thing? Play your own stations' },
        // the bus radio's own sound (all off at first)
        vol('radio_speaker', 'Radio: small speaker', 0),
        vol('radio_hiss', 'Radio: FM hiss', 0),
        vol('radio_dropouts', 'Radio: signal dropouts', 0),
        { type: 'note', text: "A radio's station button n plays the n-th station, a cassette player the first; Shift+R steps through them. An address is an MP3, AAC or Ogg stream or an .m3u/.pls playlist." },
        { type: 'custom', id: 'radio' },
      ],
    },
  ],
};

const gameplay = {
  id: 'gameplay',
  label: 'Gameplay',
  cols: [
    {
      title: 'Passengers',
      rows: [
        { type: 'select', key: 'boarding', label: 'Boarding', options: [['auto', 'Pay and take the ticket'], ['pay', 'The driver sells the ticket'], ['walk', 'Just walk in']] },
        { type: 'toggle', key: 'rear_door_boarding', label: 'Rear door boarding', help: 'Passengers get in at the rear and middle doors too: each walks to the nearest door on their side of the bus and asks for it, instead of queueing at the front. Open that door as usual (its key, all doors, or the door release)' },
        { type: 'select', key: 'pax_entry_doors', label: 'Entry doors', options: [['as_bus', 'As the bus says'], ['first', 'Front door only'], ['first_two', 'First two doors'], ['last', 'Rear door only']] },
        { type: 'toggle', key: 'pax_board_when_stopped', label: 'Passengers wait for open doors' },
        { type: 'toggle', key: 'pax_board_at_standstill', label: 'Passengers set off once the bus stands still', help: 'With Passengers wait for open doors: they walk up as soon as the bus has stopped, while you open the doors, instead of waiting until a door is open', when: (s) => !!s.pax_board_when_stopped },
        { type: 'toggle', key: 'pax_no_ticket', label: 'Pay without a ticket' },
        { type: 'slider', key: 'pax_late_tolerance_min', label: 'Accepted lateness', min: 0, max: 30, step: 1, def: 5, format: (v) => `${v} min` },
        { type: 'slider', key: 'pax_stamp_reject_percent', label: 'Validators reject a valid ticket', min: 0, max: 10, step: 0.5, def: 0, format: (v) => (v > 0 ? `${v} %` : 'Never'), help: 'The chance that a passenger has to scan a valid ticket again; a second rejection is rarer, and then they show it to the driver' },
        { type: 'select', key: 'pax_free_drive', label: 'Stops fill up in free drive', options: [['auto', 'Auto'], ['on', 'Always'], ['off', 'Only for due trips']] },
        { type: 'select', key: 'standing_chance', label: 'Standing passengers', options: [['0', 'Never'], ['5', '5%'], ['10', '10%'], ['25', '25%'], ['50', '50%'], ['100', 'Always']] },
        { type: 'select', key: 'passenger_animation', label: 'Passenger animations', options: [['original', 'Original OMSI'], ['enhanced', 'Natural (procedural)']] },
        // (drawn on this computer only; the avatars are downloaded once, about 250 MB)
        { type: 'select', key: 'character_models', label: 'Character models', options: [['original', 'Original'], ['improved', 'High quality (improved)'], ['mixed', 'Mixed (original and high quality)']], help: 'High quality draws the people with the Microsoft Rocketbox avatars and their living faces, on this computer only: servers and other players keep their own. They are downloaded once (about 250 MB).' },
        { type: 'toggle', key: 'exact_fare', label: 'Passengers pay the exact fare' },
        { type: 'toggle', key: 'pax_stand_near_stop', label: 'Passengers get up near their stop', help: 'On a long leg nobody rings and stands up more than 500 m before their stop. Off, they can do so anywhere along the way' },
        { type: 'toggle', key: 'pax_bad_driving', label: 'Passengers react to bad driving' },
        { type: 'toggle', key: 'pax_need_sign', label: 'Passengers board by the destination sign only', help: 'They get on only when the sign shows a destination that suits them, as in OMSI 2; off, a bus on duty also takes its line\'s passengers while its sign is not set' },
        { type: 'toggle', key: 'pax_make_way', label: 'Riders in the aisle make way', help: 'People standing in the bus step aside for those getting off, where there is room, and go back to their place' },
        { type: 'toggle', key: 'pax_ride_back', label: 'Some passengers ride back from the last stop', help: 'A few of those who get in at the last stops of a trip stay in the bus at the end and ride back on your next trip, if it leaves within 15 minutes. Off, everybody gets off at the last stop' },
        { type: 'toggle', key: 'passenger_connections', label: 'Passenger connections between lines', help: 'Some passengers change to another line instead of ending their trip. Single player only' },
        { type: 'slider', key: 'passenger_transfer_percent', label: 'Connection chance', min: 0, max: 100, step: 5, def: 20, format: (v) => `${v}%`, when: (s) => !!s.passenger_connections },
        { type: 'toggle', key: 'passenger_mass', label: 'Passengers add weight to the bus', help: "A full bus pulls away, brakes and climbs like the heavier vehicle it is. Off: it drives the same, full or empty" },
        { type: 'slider', key: 'passenger_weight_kg', label: 'Passenger weight', help: 'Used for passengers who come without a weight of their own. Normally 75 kg', min: 40, max: 120, step: 5, def: 75, format: (v) => `${v} kg`, when: (s) => !!s.passenger_mass },
        { type: 'toggle', key: 'passenger_hailing', label: 'Passengers signal approaching buses', help: 'People at a stop raise a hand when their bus comes. Needs the natural passenger animations' },
        { type: 'toggle', key: 'passenger_hailing_requests', label: 'Signal only at request stops', help: 'Nobody signals at a stop where the bus stops anyway: the first and last of its trip, and those the timetable has it always serve', when: (s) => !!s.passenger_hailing },
        { type: 'toggle', key: 'passenger_full_bus_reaction', label: 'Passengers react to full buses', help: 'People at a stop show that they saw it when their bus comes in full. Needs the natural passenger animations' },
        { type: 'toggle', key: 'pax_belongings', label: 'Passengers with luggage and mobility aids', help: 'Some people carry bags, backpacks, briefcases or suitcases, walk with a cane or a rollator, push a pram or use a wheelchair; they walk at their own pace, and with a pram or a wheelchair they stand by a door and press the pram button' },
        { type: 'toggle', key: 'pax_short_rides_stand', label: 'Short rides stand by a door', help: 'Passengers with no set stop who ride only a few kilometres take a free standing place near an exit rather than a seat' },
        { type: 'toggle', key: 'ibis_auto_stop', label: 'IBIS stop follows the duty' },
        { type: 'toggle', key: 'auto_announce', label: 'Arrival announcements at the stop', help: 'On depot files that keep two recordings per stop (the Chinese maps), the arrival one is played as the bus reaches the stop: the IBIS\'s next stop key, pressed as the driver would' },
        { type: 'toggle', key: 'announce_arrival', label: "…the arrival recording at the stop", help: "The \"… arrived\" half of each stop, pressed as the bus stands at it; off leaves the stops to their scripts", when: (s) => !!s.auto_announce },
        { type: 'toggle', key: 'announce_departure', label: "…the departure recording when pulling out", help: "The \"next stop is …\" half, which the bus's own scripts play; off stops the game making up for a script that does not step its counter", when: (s) => !!s.auto_announce },
        { type: 'toggle', key: 'announce_approach', label: "…the next stop on the way in", help: "A city that announces before the stop rather than when pulling out: the next stop's recording is played a distance before it, once a stop", when: (s) => !!s.auto_announce },
        { type: 'slider', key: 'announce_approach_m', label: "Approach distance", help: "How far before the stop the approach announcement plays; two stops closer together than twice this announce halfway between them", min: 20, max: 500, step: 10, def: 120, format: (v) => `${v} m`, store: round, when: (s) => !!s.auto_announce && !!s.announce_approach },
        { type: 'slider', key: 'pax_density', label: 'How many passengers', min: 0, max: 2, step: 0.1, def: 1, format: pct, store: r2 },
        { type: 'toggle', key: 'pax_stop_numbers_exact', label: "Read the map's passenger numbers exactly", help: "Passengers: a stop the map gives 0.7 to keeps 0.7 people instead of being rounded up to 1 before the density multiplies, so a quiet hour (density under 1) can leave a stop empty; off: OMSI 2's own rounding" },
        { type: 'toggle', key: 'get_up', label: 'Ability to get up (Ctrl+Shift+G)' },
        { type: 'toggle', key: 'extra_bus', label: 'Drive as an extra bus', help: "The AI's bus of your tour runs as well, and you drive beside it to take some of the passengers. Off, you drive in its place" },
        { type: 'toggle', key: 'full_tank', label: 'Start with a full tank' },
        { type: 'toggle', key: 'trip_summary', label: 'Trip summary' },
        { type: 'section', title: 'Traffic' },
        { type: 'select', key: 'ai_unsched_factor', label: 'Random traffic', options: [['25', '25%'], ['50', '50%'], ['75', '75%'], ['100', '100%'], ['150', '150%'], ['200', '200%']] },
        { type: 'section', title: 'Traffic by time of day' },
        { type: 'note', text: 'Multiplies the map traffic curve, with linear transitions between these times. 100% keeps the map unchanged.' },
        { type: 'slider', key: 'ai_traffic_00', label: 'Traffic at 00:00', min: 0, max: 300, step: 5, def: 100, format: (v) => `${v.toFixed(0)}%`, store: round },
        { type: 'slider', key: 'ai_traffic_06', label: 'Traffic at 06:00', min: 0, max: 300, step: 5, def: 100, format: (v) => `${v.toFixed(0)}%`, store: round },
        { type: 'slider', key: 'ai_traffic_09', label: 'Traffic at 09:00', min: 0, max: 300, step: 5, def: 100, format: (v) => `${v.toFixed(0)}%`, store: round },
        { type: 'slider', key: 'ai_traffic_15', label: 'Traffic at 15:00', min: 0, max: 300, step: 5, def: 100, format: (v) => `${v.toFixed(0)}%`, store: round },
        { type: 'slider', key: 'ai_traffic_18', label: 'Traffic at 18:00', min: 0, max: 300, step: 5, def: 100, format: (v) => `${v.toFixed(0)}%`, store: round },
        { type: 'slider', key: 'ai_reaction', label: 'AI reaction time', min: 25, max: 200, step: 5, def: 100, format: offPct100, store: snap(5) },
        { type: 'slider', key: 'ai_honk_factor', label: 'AI horn patience', min: 25, max: 400, step: 5, def: 100, format: offPct100, store: snap(5), help: 'How long AI drivers wait before honking at a vehicle that just stands in front of them, and between later honks; 100% is the original timing' },
        { type: 'select', key: 'ai_max_scheduled', label: 'Timetable vehicles', options: [['0', 'All'], ['10', 'At most 10'], ['25', 'At most 25'], ['50', 'At most 50']] },
        { type: 'select', key: 'ai_max_parked', label: 'Parked cars', options: [['-1', 'None'], ['0', 'Every space'], ['35', 'At most 35'], ['100', 'At most 100'], ['250', 'At most 250']] },
        // (OMSI's AIMaxHumans, #2087)
        { type: 'select', key: 'ai_max_humans', label: 'People at once', options: [['50', '50'], ['100', '100'], ['200', '200'], ['400', '400'], ['720', '720'], ['1000', '1000']] },
        { type: 'select', key: 'parked_buses_drawn', label: 'Parked buses on a server', help: 'How many of the buses parked near you are drawn; fewer take less memory', options: [['-1', 'Automatic'], ['0', 'None'], ['5', 'At most 5'], ['10', 'At most 10'], ['25', 'At most 25']] },
        // (off: an early bus waits at every stop, as in OMSI)
        { type: 'toggle', key: 'ai_wait_timed_stops_only', label: 'Timetable buses ahead of time wait only at timed stops' },
        // (#4557: an early bus blocking a one-way street; the layover and the last stop still hold it)
        { type: 'toggle', key: 'ai_never_wait_early', label: 'Timetable buses ahead of time never wait on their way' },
        // (#4680: off, a bus further back waits for the stop unless it is taken for long)
        { type: 'toggle', key: 'ai_queue_styles', label: 'Bus drivers differ in how long they queue for a stop', help: 'Each driver waits as long as their patience in a queue for a busy stop, then opens the doors where the bus stands; a late bus waits less' },
        // (#1575: one that stands is passed either way)
        { type: 'toggle', key: 'ai_overtake_buses', label: 'AI cars overtake a slow bus', help: 'On a road with one lane each way, a car behind a slow bus goes past it when the other side is free for long enough. Off: it waits until the bus stops' },
        { type: 'toggle', key: 'ai_greet', label: 'AI bus drivers greet you', help: 'Drivers of timetable buses coming the other way raise a hand to you as you meet; not every driver does' },
        { type: 'toggle', key: 'ai_varied_days', label: 'Quiet and busy days', help: 'Each start of the game draws a quieter or a busier day, and rain or snow brings fewer cars and more people at the stops. Traffic never goes above the density you chose. Off: as in OMSI 2' },
        // (off: the AI stops behind a car left standing in its lane and goes round it when it can)
        { type: 'toggle', key: 'ai_drive_through_parked', label: 'AI drives through cars parked in its lane', help: 'As in OMSI 2: for maps with cars left standing in the middle of the road where there is no way round. Off, the AI stops behind such a car and goes round it' },
        // (#2372: a honk from behind moves them on)
        { type: 'slider', key: 'ai_double_parking', label: 'Cars double-parked with their hazards on', min: 0, max: 100, step: 5, def: 0, format: (v) => (v > 0 ? `${v} %` : 'Off'), help: 'Now and then a car stops in the kerb lane for a while; honk behind it and it moves on, or up a little' },
        { type: 'slider', key: 'ai_recklessness', label: 'AI driver recklessness', min: 0, max: 100, step: 5, def: 0, format: (v) => (v > 0 ? `${v} %` : 'Off'), help: 'Off preserves ordinary AI driving; higher values make some drivers speed, run late lights, omit indicators, weave gently within their lane, or fail to yield to a bus leaving a stop. Takes effect the next time traffic is loaded' },
      ],
    },
    {
      // OMSI's own options (options.cfg)
      title: 'Simulation',
      rows: [
        { type: 'select', key: 'maintenance', label: 'Maintenance', options: [['0', 'Infinite (no wear)'], ['1', 'Very bad'], ['2', 'Bad'], ['3', 'Normal'], ['4', 'Good']] },
        { type: 'select', key: 'autosave', label: 'Autosave', options: [['off', 'Off'], ['1', 'Every minute'], ['3', 'Every 3 minutes'], ['5', 'Every 5 minutes'], ['10', 'Every 10 minutes'], ['stop', 'When the bus stops']], help: 'Saves the drive while you play, to continue it from the launcher. Leaving the game always saves it. Not in multiplayer' },
        { type: 'toggle', key: 'collision_vehicles', label: 'Collisions with vehicles' },
        { type: 'toggle', key: 'collision_objects', label: 'Collisions with objects (walls, poles)' },
        { type: 'toggle', key: 'collision_pedestrians', label: 'Collisions with people' },
        { type: 'toggle', key: 'realistic_damage', label: 'Realistic damage' },
        { type: 'toggle', key: 'damage_lamps', label: 'Lamps that fail', help: 'A blow close to a headlamp, an indicator or a tail lamp makes it flicker or go out until the bus is repaired', when: (s) => !!s.realistic_damage },
        { type: 'toggle', key: 'damage_steering', label: 'Steering damage', help: 'A hard blow at the front makes the steering pull to one side, turn slower and less far, and jam when it is wrecked, until the bus is repaired', when: (s) => !!s.realistic_damage },
        { type: 'toggle', key: 'damage_engine', label: 'Engine damage', help: 'A blow near the engine makes it smoke black, stumble and lose power, and give no drive once it is wrecked, until the bus is repaired', when: (s) => !!s.realistic_damage },
        { type: 'toggle', key: 'use_real_time', label: 'Start at the real time' },
        { type: 'toggle', key: 'use_real_date', label: "Start on today's date" },
        { type: 'toggle', key: 'use_real_year', label: "Keep today's year, even outside the map's years", when: (s) => s.use_real_date },
        // the game's clock follows this device's (the host's in multiplayer)
        { type: 'toggle', key: 'time_sync', label: 'Sync the clock with the real time (locks the time)' },
        // the weather follows the METAR report of the airport nearest the map
        { type: 'toggle', key: 'metar_sync', label: 'Sync the weather with METAR (locks the weather)' },
        { type: 'toggle', key: 'metar_sun_sync', label: 'Sync sunrise and sunset with METAR' },
        { type: 'select', key: 'metar_station', label: 'Airport', options: [['', 'Automatic']], choices: true, when: (s) => !!s.metar_sync || !!s.metar_sun_sync },
        // (in multiplayer the host's or the server's speed counts)
        { type: 'select', key: 'time_speed', label: 'Time speed (not in multiplayer or with the real-time sync)', options: [['1', 'Real time'], ['2', 'x2'], ['4', 'x4'], ['8', 'x8'], ['15', 'x15'], ['30', 'x30']] },
      ],
    },
  ],
};

const general = {
  id: 'general',
  label: 'General',
  cols: [
    {
      title: 'Interface & online',
      rows: [
        { type: 'custom', id: 'theme' },
        { type: 'custom', id: 'launcher_layout' },
        { type: 'custom', id: 'launcher_size', help: 'Grows with the window; this sets how big it is' },
        { type: 'select', key: 'units', label: 'Units', options: [['metric', 'Metric (km/h, km, °C)'], ['uk', 'British (mph, miles, yards, °C)'], ['us', 'American (mph, miles, feet, °F)']] },
        { type: 'select', key: 'time_format', label: 'Time format', options: [['24h', '24-hour'], ['12h', '12-hour (AM/PM)']] },
        { type: 'select', key: 'language', label: 'Language', raw: true, options: (s, boot) => (boot?.languages || []).map((l) => [l.code, l.name]) },
        // (texts nobody has translated: translated on this machine)
        { type: 'toggle', key: 'machine_translation', label: 'Translate the remaining texts automatically (offline, downloads 620 MB once)' },
        { type: 'toggle', key: 'launcher_rest', label: 'The launcher rests while a game runs (gives the graphics card to the game)' },
        { type: 'toggle', key: 'discord_status', label: 'Discord Rich Presence', help: 'Shows the launcher or your map, bus, line and multiplayer status in Discord.', when: (s, p) => !mobile(s, p) },
        { type: 'toggle', key: 'discord_map', label: 'Discord: the map', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_bus', label: 'Discord: the bus', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_line', label: 'Discord: the line and tour', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_stop', label: 'Discord: the next stop and the delay', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_players', label: 'Discord: multiplayer and the number of players', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'discord_buttons', label: 'Discord: buttons to the website and the community', when: (s) => s.discord_status === true },
        { type: 'toggle', key: 'disable_plugins', label: 'Disable plugins', help: 'Starts the next game without Lua or legacy OMSI plugins, including vehicle plugins. Plugin features will be unavailable. Normal bus scripts still run.' },
        ...[1, 2, 3].map((n) => ({ type: 'text', key: `ws_host_${n}`, label: `WebSocket host ${n}`, help: 'A host name or wss:// address a plugin may connect to (empty: not set). Merged with websocket-hosts.txt in the plugins folder.', placeholder: 'example.org', check: 'ws_host', when: (s) => !s.disable_plugins })),
        { type: 'toggle', key: 'remote_cockpit', label: 'Remote cockpit', help: "The bus's switches, its destination sign and a dashboard on a phone or tablet of the same network", when: (s, p) => !mobile(s, p) },
        { type: 'note', text: 'Use it only on a network you trust, such as your home Wi-Fi: what it sends is not encrypted.', when: (s, p) => !!s.remote_cockpit && !mobile(s, p) },
        { type: 'toggle', key: 'stream_overlay', label: 'Stream overlay', help: 'Your line, next stop, passengers and score on your stream, for OBS, Streamlabs or TikTok', when: (s, p) => !mobile(s, p) },
        { type: 'note', text: 'In the game: Options → Interface → Stream overlay → Set up my overlay.', when: (s, p) => !!s.stream_overlay && !mobile(s, p) },
        { type: 'select', key: 'ui_theme_pack', label: 'Theme pack', help: "The look of the menus, the panels and the loading screen: openOMSI's own, or one a mod or plugin brings", options: [['openomsi', 'openOMSI']], choices: true },
        // (larger for those who find the texts hard to read, smaller for more of the picture)
        { type: 'slider', key: 'ui_scale', label: 'Game interface size', min: 0.5, max: 2, step: 0.05, def: 1, format: pct, store: r2 },
        { type: 'toggle', key: 'ui_scale_window', label: 'Interface grows with the window' },
        // (the backgrounds only, the texts stay solid; 85 % as designed)
        { type: 'slider', key: 'ui_opacity', label: 'Interface opacity', min: 0.2, max: 1, step: 0.05, def: 0.85, format: pct, store: r2 },
        { type: 'toggle', key: 'tooltips', label: 'Name of the button under the mouse' },
        { type: 'toggle', key: 'show_fps', label: 'Frame rate in the corner' },
        { type: 'select', key: 'perf_overlay', label: 'Performance details', options: [['off', 'Off'], ['compact', 'Compact'], ['detailed', 'Detailed']] },
        { type: 'toggle', key: 'bench_log', label: 'Benchmark recording', help: 'While you play, every ten seconds the frame rate, the slow frames and where the time went are saved to the benchmarks folder in the settings folder' },
        { type: 'select', key: 'hud_style', label: 'Style of the on-screen panels', options: [['glass', 'Thin glass'], ['classic', 'Classic']], help: 'Thin glass: small see-through panels that step back while you drive. Classic: the former, larger panels' },
        { type: 'toggle', key: 'info_bar', label: 'Information bar (Shift+Y)' },
        { type: 'select', key: 'info_bar_detail', label: 'Information bar content', options: [['simple', 'Simple'], ['detailed', 'Detailed']], help: 'Simple: line, destination, time and delay. Detailed: a second row with passengers, fuel, temperatures and distance' },
        { type: 'toggle', key: 'notes', label: 'Notes in the top-left corner' },
        { type: 'toggle', key: 'notes_driving', label: 'Notes: why the bus does not move', when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_script', label: "Notes: the bus's own messages", when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_trip', label: 'Notes: the end of a trip', when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_tickets', label: 'Notes: tickets and change', when: (s) => s.notes !== false },
        { type: 'toggle', key: 'notes_change', label: 'Notes: work out the change', help: 'Show the change due in the notes; off: only the ticket asked for and the money paid', when: (s) => s.notes !== false && s.notes_tickets !== false },
        { type: 'toggle', key: 'notes_tickets_right', label: 'Notes: tickets and change on the right', help: 'Keep the ticket and change note in a panel on the right, for head tracking (TrackIR)', when: (s) => s.notes !== false && s.notes_tickets !== false },
        { type: 'toggle', key: 'chat', label: 'Chat in online games' },
        // (on top of the interface's size; Ctrl + the wheel over it in the game)
        { type: 'slider', key: 'chat_size', label: 'Chat size', min: 0.5, max: 3, step: 0.1, def: 1, format: pct, store: r1 },
        { type: 'toggle', key: 'name_tags', label: "Other players' names above their buses" },
        { type: 'select', key: 'photo_mode', label: 'Photo mode', options: [['simple', 'Simple'], ['advanced', 'Advanced (for photographers)']], help: 'Simple: the lens, the look and the frame. Advanced: a camera body - sensor size, P/A/S/M exposure with ISO and metering, white balance in kelvin, tilt-shift, histogram, focus peaking, bracketing and 16-bit PNG.' },
        { type: 'section', title: 'Navigator' },
        { type: 'toggle', key: 'navigator', label: 'Navigator (Shift+N: map, schedule, off)' },
        { type: 'toggle', key: 'nav_dynamic_arrows', label: 'Dynamic route arrows' },
        { type: 'toggle', key: 'nav_map_arrows', label: 'Map-placed route arrows' },
        { type: 'toggle', key: 'nav_ai', label: 'AI vehicles on the map' },
        { type: 'toggle', key: 'nav_ai_cars', label: 'Cars on the map too', when: (s) => s.nav_ai !== false },
        { type: 'toggle', key: 'nav_ai_all', label: 'Every timetable bus of the map', when: (s) => s.nav_ai !== false },
        { type: 'toggle', key: 'nav_surface', label: 'Map surface under the roads' },
        { type: 'toggle', key: 'nav_classic_2d', label: 'Classic 2D navigator (lightweight)' },
        { type: 'toggle', key: 'nav_3d', label: '3D buildings on the map' },
        { type: 'toggle', key: 'nav_widget', label: 'Navigator as a widget (drag it anywhere, size it at its corner)' },
        { type: 'slider', key: 'nav_size', label: 'Navigator size', min: 0.6, max: 2, step: 0.05, def: 1, format: (v) => `${Math.round(v * 100)} %` },
        { type: 'custom', id: 'corner' },
      ],
    },
    {
      // updates from the GitHub releases
      title: 'Updates',
      rows: [
        { type: 'toggle', key: 'update_check', label: 'Look for updates when the launcher starts' },
        { type: 'select', key: 'update_channel', label: 'Update channel', options: [['stable', 'Stable'], ['beta', 'Beta (for testers)']], help: 'Beta: every new version as soon as it is built, before it is tested. Back on Stable, the beta you have stays until a newer stable version comes out.', recheckUpdates: true },
        { type: 'toggle', key: 'update_auto', label: 'Install updates without asking' },
        { type: 'toggle', key: 'update_notify', label: 'Tell me about a new version during a session' },
        { type: 'toggle', key: 'presence', label: 'Count me in the website\'s "playing now" (anonymous)' },
        { type: 'toggle', key: 'hardware_id', label: 'Send servers an identifier for bans', help: "Made from this computer's ID, different for each server owner, so servers cannot match you with each other. Some servers turn away players without it." },
        { type: 'toggle', key: 'player_collisions', label: 'Collisions with other players', help: 'Multiplayer: your bus and those of players who also turned this on can crash into each other, with the usual damage. Nobody can hit you in the first 10 seconds after you appear.' },
        // our bus to the servers we join (on unless turned off; protected payware never goes)
        { type: 'toggle', key: 'lan_player_teleport', label: 'Others can move their own bus', help: 'In a LAN game you host, the other players can put their own bus elsewhere with the map or a start point. Off, only you move vehicles' },
        { type: 'toggle', key: 'share_my_bus', label: 'Share my bus with other players', help: 'Players on the server see your bus as it is: its files go to the server, which passes them on. A bus with protected (payware) models, or whose author put a noshare file in its folder, is never sent' },
        { type: 'custom', id: 'version' },
        // every setting at once: at the end, not the first control one sees
        { type: 'section', title: 'Reset' },
        { type: 'custom', id: 'reset' },
        { type: 'section', title: 'Support' },
        { type: 'custom', id: 'support' },
      ],
    },
  ],
};

/** AI Lists: no settings - the page draws its own editor (ai-lists.js). */
const aiLists = { id: 'ailists', label: 'AI Lists', page: 'ailists', cols: [], when: (s, p) => !mobile(s, p) };

// (the content test, once a tab here, is the model test of Help -> Troubleshooting now: troubleshoot.js;
// the Settings tab "Troubleshooting" leads there, settings.js)
const SETTING_HELP = {
  graphics: 'Choose the rendering style: Vanilla follows OMSI 2, Vanilla+ adds selected improvements, and Enhanced uses modern lighting and materials. Some options are available only in particular modes.',
  msaa: 'Smooths jagged edges by drawing the scene several times per pixel. Higher sample counts cost more graphics performance; temporal upscalers provide their own anti-aliasing.',
  fsr_quality: 'Choose how much AMD FSR 1 reduces the internal picture size. Lower resolutions can improve performance but lose detail; Automatic adjusts to the frame rate, while Use render scale follows the setting below.',
  render_scale: 'Sets the 3D picture resolution relative to the window. Lower scales can improve frame rate but make the picture less detailed; Automatic lets the frame-rate governor choose the scale.',
  anisotropy: 'Keeps textures clearer when viewed at a shallow angle, such as roads stretching into the distance. Higher levels use more graphics memory and processing.',
  shadow_size: 'Sets the resolution of the sun-shadow map. A larger map gives sharper shadows but uses more graphics memory.',
  ssao: 'Adds soft contact shadows where surfaces meet and in small creases. It improves depth cues but costs graphics performance.',
  shadow_casters: 'Choose which meshes are allowed to cast sun shadows. Using only meshes marked for shadows by the content can be faster.',
  detail_textures: 'Adds fine surface detail to terrain and large walls when viewed nearby; it can cost some graphics performance.',
  night_brightness: 'Raises the brightness of the night scene in Enhanced graphics. Off preserves the original night brightness.',
  led_glow: 'Sets how much LED destination displays glow and blur in Enhanced graphics. Lower values keep the individual dots sharper.',
  led_mips: 'Controls how LED destination displays are softened with distance. Lower values keep dots sharper but can make them shimmer; higher values look calmer.',
  shadow_blobs: "Draws OMSI's shadow meshes beneath vehicles. These are separate from the sun shadows setting.",
  reflections: 'Controls reflections on reflective surfaces. Changes apply immediately; turning reflections back on after disabling them takes effect the next time the game starts.',
  clouds: 'Shows or hides clouds in the sky.',
  cloud_quality: 'Sets the quality of volumetric clouds in Enhanced graphics. Lower quality draws them faster with less detail.',
  street_light: 'Controls Enhanced street lighting. Automatic disables the more costly lighting on small or shared graphics chips.',
  rain_quality: 'Sets the amount of rain detail, including drops on windows and wheel spray. Lower quality is faster; Low uses OMSI 2-style rain on the glass.',
  puddles: 'Controls reflections on wet roads. Lower quality limits the reflected area and work; Off removes wet-road reflections without disabling reflections on paint or glass.',
  windy_trees: "Lets tree leaves bend and sway with the wind and gusts. With no wind, the leaves remain still.",
  driving_motion_blur_intensity: 'Sets how strongly the view streaks away from the centre as the bus gains speed. The HUD stays sharp; this only applies when Driving motion blur is enabled.',
  fullscreen: 'Switches the game window between windowed and fullscreen.',
  resolution: 'Sets the size of the game window. This does not change the monitor resolution.',
  vsync: "Waits for the screen's refresh before showing each frame, which can prevent tearing. Waiting may limit the frame rate to the display's refresh rate.",
  sim_thread: 'Runs AI traffic, people, and scenery scripts on another processor core alongside rendering. This can improve performance; AI cars update one frame later. Takes effect after restarting the game.',
  max_fps: 'Sets the highest frame rate the game will try to draw. The screen refresh rate follows your display; Unlimited removes the game-side cap.',
  graphics_api: 'Choose the graphics interface used by the game. Automatic tries a suitable available option; changing it can help with driver or device problems and takes effect after restarting.',
  view_distance: 'Sets how far the world is drawn. Longer distances show more of the map but use more memory and graphics time.',
  max_obj_dist: 'Sets the farthest distance at which scenery objects are drawn. A shorter distance can improve performance but makes distant objects disappear sooner.',
  min_obj_size: 'Sets the smallest objects the game draws. Fewer small objects can improve performance; All keeps even tiny objects visible.',
  mirror_size: 'Sets the resolution used to draw bus mirrors. Higher resolutions are clearer but use more graphics memory and processing; Off disables mirror rendering.',
  mirror_refresh: 'Sets how often bus mirrors are redrawn. Every frame is smoothest but can cost substantial performance; Economical updates them less often.',
  light_mode: 'Reduces graphics work on slower phones by lowering the smallest render scale and simplifying several effects. Automatic enables it when the phone cannot keep up.',
  mirror_quality: 'In Enhanced graphics, choose whether mirrors use the full scene lighting and sky or the simpler standard shading.',
  mirror_hud_every_frame: 'Updates the in-cab mirror panels every frame instead of taking turns with the other mirrors. This is smoother but costs more performance.',
  mirror_shadows: "Shows the sun's shadows in bus mirrors. The mirrors reuse the scene's shadow maps rather than drawing a separate shadow pass.",
  mirror_particles: 'Shows exhaust smoke and wheel spray in bus mirrors, as in OMSI 2.',
  texture_compression: 'Compresses textures as they load to reduce memory use. Compressed textures can look slightly different; the setting affects loading.',
  gpu_texture_compression: 'Uses supported GPU texture compression formats to reduce graphics memory use. Takes effect the next time the game starts.',

  touch_door_mode: 'Choose how on-screen door buttons address vehicle doors: by physical door number or by the bus-specific OMSI trigger.',
  touch_pedal_length: 'Changes the length of the on-screen accelerator and brake pedals. Longer pedals provide more room for precise finger movement.',
  touch_pedal_deadzone: 'Sets how far a finger may rest on an on-screen pedal before it starts applying throttle or brake. Increase it if resting fingers cause input.',
  touch_on_foot_hud: 'Keeps the vehicle control buttons visible while walking on foot on Android.',
  touch_camera_mode: 'Choose whether the mobile camera is turned by dragging, on-screen arrows, or both.',
  touch_camera_return: 'Returns the mobile camera to its previous direction when you release an on-screen camera arrow.',
  drive_keys: 'Choose the keyboard layout used to steer and control the bus. Custom controls uses the bindings on the Controls page.',
  steering_linear: "Makes keyboard steering turn at OMSI's steady rate rather than easing into the turn.",
  old_steering: 'Leaves the steering wheel where keyboard or gamepad input put it. Turn the wheel back yourself to straighten the bus.',
  red_steer_spd: 'Slows keyboard steering as the bus gains speed, matching OMSI 2 redSteerSpd behavior.',
  mouse_sens: 'Sets how far the steering wheel turns for a given mouse movement while mouse steering is active.',
  mouse_pedal_strength: 'Sets how much mouse movement is needed to reach full throttle or braking when the mouse operates the pedals.',
  mouse_smooth: 'Eases the steering wheel toward the cursor instead of following it immediately. Turn it off for OMSI-style direct movement.',
  mouse_hold: "Keeps the cursor captured while mouse steering is active, allowing the wheel to reach full lock beyond the window edge. Turn it off to use the system crosshair.",
  mouse_right_off: 'Lets a right click end mouse steering, as in OMSI 2.',
  blinker_cancel: "Turns an indicator off after a turn when the bus's script supports it. Turn it off to leave indicators active until you switch them off yourself.",
  brake_hold: 'Keeps the keyboard brake applied until you press the throttle, matching OMSI 2 behavior.',
  key_pedal_speed: 'Sets how quickly the throttle and brake keys press their virtual pedals. Lower values give finer control; 100% is OMSI speed.',
  auto_clutch: 'Operates the clutch for you in buses with a manual gearbox.',
  auto_shift: 'Shifts a manual gearbox automatically according to engine speed.',
  wheel_range: "Sets your steering wheel's rotation from lock to lock. Use the rotation supported by your wheel.",
  wheel_lock: 'Sets how much of your physical wheel rotation corresponds to the bus reaching full steering lock. Automatic follows the bus settings.',
  pedal_throttle: 'Adjusts how strongly the physical throttle pedal affects the in-game throttle.',
  pedal_brake: 'Adjusts how strongly the physical brake pedal affects in-game braking.',
  momentary_gears: 'Returns an H-pattern shifter to neutral as soon as you release a gear. Use this when your shifter has no separate neutral control.',
  arrows_switch_cams: 'With a steering wheel, makes the arrow keys change camera views instead of turning your head.',
  ctrl_background: 'Keeps processing controller input while the game window is not active.',
  pad_type: 'Selects the button layout used for the connected gamepad. Automatic detects the controller type.',
  pad_buttons: 'Enables the default gamepad button assignments for indicators, doors, cameras, gears, the menu, and pause.',
  pad_steer_speed: 'Sets how quickly the gamepad stick turns the bus steering. Higher values turn more quickly.',
  pad_steer_smooth: 'Smooths changes in gamepad steering. Higher values reduce abrupt movement but make steering respond more slowly.',
  pad_deadzone: 'Ignores small gamepad stick movements around the centre. Increase it if the bus steers when the stick is untouched.',
  pad_steer_linear: 'Makes a gamepad stick behave like a physical steering wheel, including when a wheel is detected as a gamepad.',
  ff_invert: 'Reverses force-feedback direction for wheels that do not have their own saved direction setting.',
  ff_road_vib: 'Sets the force-feedback vibration caused by road texture.',
  ff_fade: 'Sets how long impact and road vibrations take to fade away. Off stops the vibration as soon as its cause ends.',

  seat_y: 'Moves the driver viewpoint forward or backward from the bus’s saved seat position.',
  seat_z: 'Moves the driver viewpoint up or down from the bus’s saved seat position.',
  seat_x: 'Moves the driver viewpoint right or left from the bus’s saved seat position.',
  seat_pitch_deg: 'Tilts the driver viewpoint up or down from the bus’s saved head angle.',
  'Field of view': 'Sets the vertical field of view. Default uses the game’s normal view; with triple screens, Default derives the view from the screen measurements.',
  look_sens: "Sets how quickly the view turns when you look around with the mouse. 100% matches OMSI's sensitivity.",
  right_stick_look: 'Uses the gamepad’s right stick to turn the camera view.',
  look_smoothing_ms: 'Sets how long the view takes to reach the direction indicated by the mouse or stick. Off turns immediately, as in OMSI 2.',
  head_idle: 'Adds a small natural head sway while the bus is standing still. Off removes the sway.',
  head_idle_pace: 'Sets the speed of the natural head sway while standing still. 100% is the designed pace.',
  steer_look: 'Turns the driver’s camera with the steering wheel while in the cockpit.',
  steer_look_angle: 'Sets how far the driver’s view turns when the steering reaches full lock.',
  steer_look_response: 'Sets how quickly the driver’s view follows steering movement.',
  head_movement: 'Moves the camera with the bus’s acceleration and motion.',
  driverview_smooth: 'Fades smoothly between camera perspectives instead of switching instantly.',
  hands_in_cab: 'Shows the driver’s hands on the steering wheel in the cockpit view.',
  driver_like_omsi: 'Uses OMSI 2’s seated driver pose, with the driver leaning back and hands off the wheel.',
  alt_view: 'Changes mouse-button camera controls: right-click turns and Shift+right-click zooms. Turn it off for OMSI-style right-click zoom and wheel-button turning.',
  mirror_hud: 'Chooses which bus mirror panels are drawn over the cockpit view. Ctrl+M toggles the panels.',
  precision_zoom: "Makes mouse zoom follow the field-of-view curve instead of OMSI's linear zoom.",
  camera_collision: 'Prevents the outside camera from moving through objects.',
  driver: 'Shows the driver at the wheel in outside camera views.',
  head_tracking: 'Enables a supported head tracker such as TrackIR, OpenTrack, or Tobii to control the view.',
  head_tracking_source: 'Selects the head-tracking input source. Automatic uses a detected Tobii device or active OpenTrack data.',
  tobii_edges: 'With Tobii tracking, looking toward the edge of the screen turns the view farther in that direction.',
  head_tracking_yaw_sens: 'Sets how strongly left and right head rotation turns the view. 100% is 1:1; lower values are finer.',
  head_tracking_pitch_sens: 'Sets how strongly up and down head rotation turns the view. 100% is 1:1; lower values are finer.',
  head_tracking_roll_sens: 'Sets how strongly head tilt rolls the view. 100% is 1:1; lower values are finer.',
  head_tracking_invert_yaw: 'Reverses the direction of left and right head rotation.',
  head_tracking_invert_pitch: 'Reverses the direction of up and down head rotation.',
  head_tracking_invert_roll: 'Reverses the direction of head tilt.',
  head_tracking_x_sens: 'Sets how strongly moving your head left or right moves the virtual viewpoint. 100% is 1:1.',
  head_tracking_y_sens: 'Sets how strongly moving your head up or down moves the virtual viewpoint. 100% is 1:1.',
  head_tracking_z_sens: 'Sets how strongly moving your head forward or backward moves the virtual viewpoint. 100% is 1:1.',
  head_tracking_invert_x: 'Reverses left and right head-position movement.',
  head_tracking_invert_y: 'Reverses up and down head-position movement.',
  head_tracking_invert_z: 'Reverses forward and backward head-position movement.',
  triple_screen: 'Enables separate perspective projections for a three-screen setup. OpenXR takes priority when a headset is active.',
  triple_span: 'Starts the game across three equal monitors in one borderless window. Restart the game for changes to take effect.',
  triple_hud_center: 'Keeps the navigator, menus, and information display on the centre monitor.',
  triple_width_mm: 'Sets the visible width of one screen, excluding its frame.',
  triple_distance_mm: 'Sets the distance from your eyes to the centre screen. This helps calculate the correct three-screen field of view.',
  triple_bezel_mm: 'Sets the combined width of the two screen frames at each join.',
  triple_left_angle_deg: 'Sets how far the left screen turns inward from a flat row.',
  triple_right_angle_deg: 'Sets how far the right screen turns inward from a flat row.',
  triple_eye_height_mm: 'Sets the vertical offset of your eyes from the centre of the screens.',
  vr: 'Enables the OpenXR headset rendering path. Available on supported Windows systems.',
  vr_scale: 'Sets the resolution used for each eye. Lower values can improve headset performance but make the picture less detailed.',
  vr_head_smoothing_ms: 'Smooths small changes in headset tracking. Higher values can steady the view but add delay.',
  vr_mirror_rate: 'Sets how often the headset view is copied to the monitor. Lower rates save work; Every frame is smoothest.',
  vr_desktop_mirror: 'Shows the headset view in the game window on the monitor.',

  volume: 'Sets the overall game volume. Individual sound sliders below adjust their own parts of the mix.',
  vol_announce: 'Sets the volume of stop announcements from the bus you are driving.',
  vol_own_bus: 'Sets the volume of the bus you are driving, including its engine, drivetrain, and interior.',
  vol_radio: 'Sets the bus radio volume independently of the own-bus volume.',
  vol_wet_road: 'Sets the volume of tyre hiss on wet roads.',
  vol_passengers: 'Sets the volume of passenger voices.',
  vol_ai: 'Sets the volume of other traffic and AI vehicles.',
  vol_scenery: 'Sets the volume of sounds made by scenery and nearby surroundings.',
  vol_traction: 'Sets the volume of the driven vehicle’s motor, including trams and trolleybuses.',
  doppler: 'Raises the pitch of sounds as they approach and lowers it as they move away.',
  ambient: 'Plays recorded sounds of places, weather, wildlife, and town life.',
  vol_ambient: 'Sets the volume of ambient recordings.',
  pax_voices: 'Choose which passenger speech is audible: greetings and ticket requests, only ticket requests, or none.',
  voice_mode: 'Choose whether voice chat uses push-to-talk or an open microphone for nearby players.',
  voice_input_device: 'Selects the microphone used for voice chat. Automatic uses the system’s default input device.',
  voice_mic_gain: 'Sets how strongly the microphone signal is amplified before it is sent to other players.',
  voice_threshold_db: 'Sets the microphone level that must be reached before open-microphone voice chat sends speech.',
  voice_volume: 'Sets the overall volume of other players’ voices.',
  voice_volume_nearby: 'Sets the volume of nearby players’ voice chat.',
  voice_volume_radio: 'Sets the volume of voice chat sent over the radio channel.',
  voice_range: 'Sets how far away players can hear nearby voice chat in a session you host.',
  voice_talker_list: 'Shows a list of players whose voices you can currently hear.',
  milezero_volume: 'Sets the volume of the MileZero radio integration.',
  radio_speaker: 'Controls how strongly the radio sounds as though it is playing through a small dashboard speaker, with less deep bass and bright treble.',
  radio_hiss: 'Sets the amount of FM hiss added to the bus radio.',
  radio_dropouts: 'Sets how often the bus radio signal briefly drops out.',

  boarding: 'Choose how passengers board: handle fares and tickets, sell tickets as the driver, or let passengers walk straight in.',
  pax_entry_doors: 'Choose which doors passengers use to board. As the bus says follows the doors defined by that vehicle.',
  pax_board_when_stopped: 'Makes passengers wait until the bus stops and a door is open before boarding.',
  pax_no_ticket: 'Allows passengers to pay without receiving a ticket.',
  pax_late_tolerance_min: 'Sets how many minutes late a bus may be before passengers reject the trip.',
  pax_free_drive: 'Choose whether stops fill with passengers in free drive, and whether that depends on whether a trip is due.',
  standing_chance: 'Sets the chance that a passenger will stand instead of taking an available seat.',
  passenger_animation: 'Choose the passenger movement style: original OMSI animations or natural procedural animations.',
  exact_fare: 'Passengers pay the exact fare and do not expect change.',
  pax_bad_driving: 'Lets passengers complain about rough driving and, in some cases, leave at the next stop.',
  passenger_transfer_percent: 'Sets the share of passengers who can change lines and actually make a connection. The normal chance is 20%.',
  ibis_auto_stop: 'Keeps the IBIS stop selection in step with the active duty.',
  pax_density: 'Scales the number of passengers waiting at stops and riding the bus. Lower values make maps less crowded.',
  get_up: 'Allows you to leave the bus and walk around using Ctrl+Shift+G.',
  full_tank: 'Starts each newly created bus with a full fuel tank. A saved situation keeps its saved fuel level.',
  trip_summary: 'Shows a summary of the completed trip, including its stops and performance.',
  ai_unsched_factor: 'Scales the map’s random traffic density. 100% keeps the map setting unchanged.',
  ai_traffic_00: 'Scales map traffic around this time of day. Values between the listed times are interpolated; 100% keeps the map unchanged.',
  ai_traffic_06: 'Scales map traffic around this time of day. Values between the listed times are interpolated; 100% keeps the map unchanged.',
  ai_traffic_09: 'Scales map traffic around this time of day. Values between the listed times are interpolated; 100% keeps the map unchanged.',
  ai_traffic_15: 'Scales map traffic around this time of day. Values between the listed times are interpolated; 100% keeps the map unchanged.',
  ai_traffic_18: 'Scales map traffic around this time of day. Values between the listed times are interpolated; 100% keeps the map unchanged.',
  ai_reaction: 'Scales how quickly AI drivers react to changes in traffic. 100% uses the normal timing.',
  ai_max_scheduled: 'Limits the number of timetable vehicles active at once. All removes this limit.',
  ai_max_parked: 'Limits the number of parked cars placed on the map. Every space uses all available parking spaces.',
  ai_max_humans: 'Sets the maximum number of people the game keeps active at once.',
  ai_wait_timed_stops_only: 'When timetable buses are early, makes them wait only at stops with a scheduled time.',
  ai_never_wait_early: 'Prevents early timetable buses from waiting along the way; scheduled layovers and the final stop still apply.',
  maintenance: 'Sets how quickly vehicles wear out. Infinite disables wear; other levels range from very poor to good condition.',
  collision_vehicles: 'Allows collisions between the bus and other vehicles.',
  collision_objects: 'Allows collisions with scenery objects such as walls and poles.',
  collision_pedestrians: 'Allows collisions with people.',
  realistic_damage: 'Enables vehicle damage such as dents, cracked windows, and reduced engine performance after impacts.',
  use_real_time: 'Starts a drive using the computer’s current time.',
  use_real_date: 'Starts a drive using today’s date instead of the date chosen for the duty.',
  use_real_year: 'Uses the current year even when it falls outside the map’s supported years. Only applies when today’s date is enabled.',
  time_sync: 'Keeps the in-game clock aligned with the real clock, locking manual time changes.',
  metar_sync: 'Uses the nearest airport’s METAR report to set the weather, locking manual weather changes.',
  metar_sun_sync: 'Uses the nearest airport’s METAR data to set sunrise and sunset times.',
  metar_station: 'Selects the airport METAR station used for weather or sunrise and sunset synchronization. Automatic chooses one for the map.',
  time_speed: 'Sets how quickly in-game time passes. This setting does not apply in multiplayer or while real-time synchronization is on.',

  units: 'Choose the units used for speeds, distances, and temperatures in the game interface.',
  time_format: 'Choose whether times are shown in 24-hour or 12-hour AM/PM format.',
  language: 'Sets the language used for the game interface.',
  machine_translation: 'Translates interface text that has no human translation using an offline model downloaded once to this device.',
  launcher_rest: 'Pauses the launcher while a game runs so the game can use more of the graphics card.',
  discord_map: 'Choose whether your current map is included in Discord Rich Presence.',
  discord_bus: 'Choose whether the bus you are driving is included in Discord Rich Presence.',
  discord_line: 'Choose whether your line and tour are included in Discord Rich Presence.',
  discord_stop: 'Choose whether your next stop and schedule delay are included in Discord Rich Presence.',
  discord_players: 'Choose whether your multiplayer session and player count are included in Discord Rich Presence.',
  discord_buttons: 'Choose whether Discord Rich Presence shows links to the website and community.',
  ui_scale: 'Sets the size of game interface text, menus, the timetable, and the navigator.',
  ui_scale_window: 'Scales the game interface up as the window becomes taller than 1080 pixels.',
  ui_opacity: 'Sets how transparent the backgrounds of the game interface panels are; text remains solid.',
  tooltips: 'Shows the name of the interface control under the mouse pointer.',
  show_fps: 'Shows the current frame rate in a corner of the screen.',
  perf_overlay: 'Choose how much live performance information is displayed, or turn the overlay off.',
  info_bar: 'Shows or hides the information bar at the top of the screen. Shift+Y toggles it while driving.',
  notes: 'Shows short driving notes such as why the bus will not move, ticket details, and service messages.',
  notes_driving: 'Shows notes explaining what is keeping the bus from moving, such as the handbrake, engine, or doors.',
  notes_script: 'Shows messages written by the bus’s own scripts, including announcements.',
  notes_trip: 'Shows notes about the end of a trip and the next trip.',
  notes_tickets: 'Shows what a passenger asks for, what they paid, and the change due.',
  chat: 'Shows the chat panel during online games.',
  chat_size: 'Sets the size of chat text relative to the game interface. You can also adjust it with Ctrl and the mouse wheel over chat.',
  name_tags: 'Shows other players’ names above their buses.',
  navigator: 'Shows or hides the navigator, which can display the map and schedule. Shift+N cycles its modes.',
  nav_dynamic_arrows: 'Shows route guidance arrows generated dynamically over the road.',
  nav_map_arrows: 'Shows route arrows placed in the map content.',
  nav_ai: 'Shows or hides AI vehicles on the navigator map.',
  nav_ai_cars: 'Includes AI cars as well as buses and trolleybuses on the map.',
  nav_ai_all: 'Shows every timetable vehicle across the map, not only vehicles near you. This can be heavier on large maps.',
  nav_surface: 'Draws the map’s ground, water, woods, buildings, and paved surfaces below the roads.',
  nav_classic_2d: 'Uses a lightweight top-down navigator without detailed surfaces, 3D buildings, or shadows.',
  nav_3d: 'Draws buildings in 3D with shadows and tilts the city map when zoomed in.',
  nav_widget: 'Lets you move and resize the navigator as a floating widget.',
  nav_size: 'Sets the size of the navigator and its widget.',
  update_check: 'Checks for new versions when the launcher starts.',
  update_auto: 'Installs updates automatically instead of asking first.',
  update_notify: 'Shows a notice when a new version becomes available while you are driving.',
  presence: 'Adds an anonymous count to the website’s “playing now” total.',

  '@preset': 'Choose a graphics quality preset to set several graphics options together. You can adjust individual options afterward.',
  '@optimise': 'Measures this device and recommends graphics settings intended to balance picture quality and performance.',
  '@nvidia_dlss_install': 'Shows whether the optional NVIDIA DLSS runtime is available and provides its installation steps when supported.',
  '@profiles': 'Save, load, import, and export named graphics settings profiles. Profiles do not include window size or fullscreen.',
  '@theme': 'Choose the launcher’s light, dark, or system-matched appearance.',
  '@launcher_layout': 'Choose how the launcher arranges the map, duty, and bus selection controls.',
  '@radio': 'Add, edit, and remove radio stations used by compatible bus radios.',
  '@corner': 'Choose which screen corner the navigator widget uses by default.',
  '@version': 'Shows the installed version and provides update-channel and version information.',
  '@reset': 'Restores settings to their defaults. The confirmation explains which saved items are kept.',
  '@support': 'Creates a support package with diagnostics and logs for a bug report. Review the package before sharing it.',
  'Change the keys': 'Opens the Controls page to change keyboard bindings.',
  'Set up a wheel or pedals': 'Opens controller setup to assign your wheel, pedals, and other controller inputs.',
  'Reset wheel settings': 'Restores the wheel rotation, steering lock, and force-feedback settings to their defaults.',
  'Reset the seat position': 'Returns the driver viewpoint to the position supplied by the bus.',
  'Reset head-tracking axes': 'Restores the head-tracking axis sensitivities and inversion switches to their defaults.',
  'Change the VR keys': 'Opens the Controls page to change virtual-reality keyboard bindings.',
};

function describeSettings(tabs) {
  for (const tab of tabs) {
    for (const row of tab.cols.flatMap((col) => col.rows)) {
      if (row.help || ['section', 'note'].includes(row.type)) continue;
      const key = typeof row.key === 'string' ? row.key : row.id ? `@${row.id}` : row.label;
      if (SETTING_HELP[key]) {
        row.help = SETTING_HELP[key];
      } else if (key?.startsWith('vol_')) {
        row.help = `Sets the volume of ${row.label.toLowerCase()}.`;
      } else if (key?.startsWith('radio_')) {
        row.help = `Sets the ${row.label.toLowerCase()} effect added to the bus radio sound.`;
      } else if (key?.startsWith('head_tracking_') && key.endsWith('_sens')) {
        row.help = `Sets how strongly this head-tracking axis moves the view. 100% is 1:1; lower values are finer.`;
      } else if (key?.startsWith('head_tracking_invert_')) {
        row.help = `Reverses movement on the ${key.slice('head_tracking_invert_'.length)} head-tracking axis.`;
      } else if (key?.startsWith('discord_')) {
        row.help = `Choose whether ${row.label.replace('Discord: ', '').toLowerCase()} is included in Discord Rich Presence.`;
      } else if (key?.startsWith('notes_')) {
        row.help = `Choose whether ${row.label.replace('Notes: ', '').toLowerCase()} appears in the game's driving notes.`;
      } else if (key?.startsWith('ai_traffic_')) {
        row.help = 'Scales map traffic around this time of day. Values between the listed times are interpolated; 100% keeps the map unchanged.';
      }
    }
  }
  return tabs;
}

export const SETTINGS_TABS = describeSettings([graphics, driving, camera, sound, gameplay, general, aiLists]);

/** The settings a saved graphics profile holds (`GRAPHICS_PROFILE_KEYS`). */
export const GRAPHICS_PROFILE_KEYS = [
  'graphics', 'msaa', 'render_scale', 'upscaler', 'upscale_quality', 'frame_generation', 'fsr_quality', 'fsr_sharpness', 'dlss_sharpness', 'anisotropy', 'shadow_size', 'ssao', 'ssao_cheap', 'shadows', 'shadow_casters', 'shadow_distance', 'detail_textures', 'ground_bump', 'colour_grade', 'colour_saturation', 'colour_contrast', 'tone_mapping', 'brightness', 'night_brightness', 'nightmap_glow', 'led_glow', 'led_mips', 'shadow_blobs', 'lamp_shadows', 'reflections', 'road_glare', 'traffic_headlights', 'clouds', 'cloud_quality', 'street_light', 'rain_quality', 'vehicle_smoke', 'puddles', 'windy_trees', 'window_frost', 'detailed_trees', 'sun_glow', 'road_snow', 'procedural_dirt', 'ray_tracing', 'rt_gi', 'light_shadows', 'cloud_shadows', 'light_glow', 'volumetric_fog',
  'vsync', 'max_fps', 'min_fps', 'view_distance', 'max_obj_dist', 'min_obj_size', 'object_complexity', 'mirror_size', 'mirror_refresh', 'mirror_quality', 'mirror_hud_every_frame', 'mirror_hud_blinkers', 'video_memory', 'texture_compression', 'gpu_texture_compression',
];
