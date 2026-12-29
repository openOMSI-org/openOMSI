// `ctrl_deadzone_axes` ("throttle=0.12;brake=0.08"), read and written as the game does (dead_zones.rs).
const ALIAS = { steering: 'steer', wheel: 'steer', gas: 'throttle' };

const axisOf = (part) => {
  const [name, value] = part.split(/=(.*)/s);
  if (value === undefined || !Number.isFinite(Number(value.trim().replace(',', '.') || NaN))) return null;
  const n = name.trim().toLowerCase();
  return ALIAS[n] || n;
};

const partsOf = (spec) => String(spec || '').split(';').map((p) => p.trim()).filter(Boolean);

/** The axis's own zone, or null where it follows the general one. */
export function zoneOf(spec, axis) {
  const part = partsOf(spec).filter((p) => axisOf(p) === axis).pop();
  return part ? Math.min(0.3, Math.max(0, Number(part.split('=')[1].trim().replace(',', '.')))) : null;
}

export function withZone(spec, axis, v) {
  const kept = partsOf(spec).filter((p) => axisOf(p) !== axis);
  if (v != null) kept.push(`${axis}=${Math.round(v * 100) / 100}`);
  return kept.join(';');
}
