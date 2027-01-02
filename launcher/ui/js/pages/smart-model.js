// The rules of the AI page (smart.js), without anything drawn.

export const gigabytes = (bytes) => (bytes >= 1e9 ? (bytes / 1e9).toFixed(1) + ' GB' : Math.max(1, Math.round(bytes / 1e6)) + ' MB');

export const BUSY = ['running', 'checking'];

const FITS = {
  gpu: ['ok', 'Runs on the graphics card'],
  cpu: ['ok', 'Runs on the processor'],
  tight: ['warn', 'Tight on memory'],
  too_big: ['danger', 'Too big for this computer'],
};
/** How a model suits this computer, as a tag: [kind, text], or null when it is not known. */
export const fitTag = (fit) => FITS[fit] || null;

/** The models that can be chosen now: [id, name] pairs. */
export function installed(local) {
  if (!local) return [];
  return [...local.models.filter((m) => m.progress?.state === 'done'), ...local.own].map((m) => [m.id, m.name]);
}

export const downloading = (local) => !!local && [local.engine, ...local.models].some((x) => BUSY.includes(x.progress?.state));

/** `config` with the value at `path` ('vehicles.interval_s') changed. */
export function changed(config, path, value) {
  const [group, key] = path.split('.');
  return key ? { ...config, [group]: { ...config[group], [key]: value } } : { ...config, [group]: value };
}

/** Another service begins with its own address and no model. */
export const withService = (config, provider) => ({ ...config, external: { provider, endpoint: '', model: '' }, vehicles: { ...config.vehicles, model: '' }, passengers: { ...config.passengers, model: '' } });

/** The models of one place mean nothing in the other. */
export const withSource = (config, source) => ({ ...config, source, vehicles: { ...config.vehicles, model: '' }, passengers: { ...config.passengers, model: '' } });
