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

/** The models recommended for this computer, the best first, and all others. */
export const sorted = (models) => {
  const advised = ['best', 'smartest'].flatMap((advice) => models.filter((m) => m.advice === advice));
  return [advised, models.filter((m) => !advised.includes(m))];
};

/** Those of `models` that are downloaded: [id, name] pairs. */
export const ready = (models) => models.filter((m) => m.progress?.state === 'done').map((m) => [m.id, m.name]);

/** The language models that can be chosen now. */
export const installed = (local) => (local ? [...ready(local.models), ...local.own.map((m) => [m.id, m.name])] : []);

/** Whether a voice knows `language`; an empty list stands for all of the game's. */
export const speaks = (item, language) => !item.languages?.length || item.languages.includes(language.split('-')[0]);

/** Whether something of `place` (the language models, or the voices) is being downloaded. */
export const downloading = (place) => !!place && [place.engine, ...(place.models || []), ...(place.voices || []), ...(place.ears || [])].some((x) => BUSY.includes(x.progress?.state));

/** `config` with the value at `path` ('vehicles.interval_s') changed. */
export function changed(config, path, value) {
  const [group, key] = path.split('.');
  return key ? { ...config, [group]: { ...config[group], [key]: value } } : { ...config, [group]: value };
}

/** `st` with the downloads as `llm_progress` tells them. */
export function progressed(st, progress) {
  const now = (x, id = x.id) => ({ ...x, progress: progress[id] || x.progress });
  const { local, speech } = st;
  return {
    ...st,
    local: local && { ...local, engine: now(local.engine, 'engine'), models: local.models.map((m) => now(m)) },
    speech: speech && { ...speech, engine: now(speech.engine, 'speech'), voices: speech.voices.map((m) => now(m)), ears: speech.ears.map((m) => now(m)) },
  };
}

/** Another service begins with its own address and no model. */
export const withService = (config, provider) => ({ ...config, external: { provider, endpoint: '', model: '' }, vehicles: { ...config.vehicles, model: '' }, passengers: { ...config.passengers, model: '' } });

/** The models of one place mean nothing in the other. Vehicles ask so often that a service, which
 * may cost money, begins without them. */
export const withSource = (config, source) => ({ ...config, source, vehicles: { ...config.vehicles, model: '', enabled: config.vehicles.enabled && source !== 'external' }, passengers: { ...config.passengers, model: '' } });

/** Whether the launcher can tell of the AI now: nothing more urgent is open, and nobody is driving. */
export const canTell = (s) => !!s.smartNews && !(s.onboarding || s.autoSetup || s.crash || s.disconnected || s.changelog || s.settings?.crash_reports === 'ask' || s.poll?.instances?.length);
