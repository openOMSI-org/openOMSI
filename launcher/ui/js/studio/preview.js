// Only the desktop Setvars dialog imports this module. One stage owns one bus.
// Changing a Setvar reuses its buffers and texture cache, including for thumbnails.
import { createStage } from './stage.js';

const invoke = (action, data) => window.__TAURI__.core.invoke('studio_preview', { action, data });
const url = window.__TAURI__.core.convertFileSrc('studio', 'omsi').replace(/\/$/, '') + '/';
const views = ['studio-home', 'studio-rear', 'studio-roof', 'passenger', 'driver'];
const lower = s => s.trim().toLowerCase();

export async function load(host, pins, bus, stop, signal) {
  const meta = await invoke('load', { bus: bus.file });
  const id = meta.id;
  let stage, revision = 0, pictures = 0, result, data, place, overview, selected;
  const dispose = () => {
    revision++;
    pictures++;
    stage?.dispose();
    invoke('release', { id }).catch(() => {});
  };
  if (signal.aborted) return dispose();
  signal.addEventListener('abort', dispose, {once:true});
  const response = await fetch(url + id + '/mesh', {signal});
  if (!response.ok || !meta.meshes.length) throw Error('Model unavailable');
  const buffer = await response.arrayBuffer();
  if (signal.aborted) return;
  stage = createStage(host, pins, url, stop);
  stage.build(meta, buffer);
  const vars = new Map(meta.vars.map(v => [lower(v.name), v]));
  const resolve = name => vars.get(lower(name)) || {name};

  return {
    options: name => Object.keys(resolve(name).options || {}),
    async update(paintName, setvars, lights) {
      const rev = ++revision;
      const valid = () => rev === revision;
      const paint = meta.paints.find(p => lower(p.name) === lower(paintName || bus.default_paint || meta.bus.paint || ''))
        || meta.paints[0];
      const args = {id, paint:paint.name, setvars, light:lights ? 2 : 0, line:'', dest:''};
      const fast = await invoke('sample', args);
      if (!valid()) return;
      stage.apply(fast, meta.paints.indexOf(paint), args.light);
      const [state] = await Promise.all([invoke('eval', args), invoke('screen', args)]);
      if (!valid()) return;
      data = args;
      result = state;
      stage.display(args.line, args.dest);
      return rev;
    },
    controls(doors, night, spin) {
      stage.doors(doors);
      stage.night(night);
      stage.spin(spin);
    },
    turn(view) {
      overview = null;
      stage.view(views.indexOf(view));
    },
    inside: name => result?.anchors[resolve(name).name]?.inside,
    position: () => place?.p,
    angle: radians => place && stage.focus(place, radians),
    pins(entries, show, values, pick, all) {
      const list = [];
      const interior = stage.bookmark().inside;
      if (show && result) for (const [name, entry] of entries) {
        const variable = resolve(name);
        const anchor = result.anchors[variable.name];
        if (!anchor || (!all && !anchor.active && !Object.hasOwn(values, name))) continue;
        for (const location of stage.locations(variable, result)) {
          if (location.inside !== interior) continue;
          list.push({ name, place:location, tip:entry.label, changed:Object.hasOwn(values, name) });
        }
      }
      stage.markers(list, (items, point) => pick(items.map(item => item.name), point));
    },
    select(name, point, auto) {
      if (!result) return;
      if (!name) {
        if (overview) stage.restore(overview);
        overview = selected = place = null;
        return;
      }
      const spots = stage.locations(resolve(name), result);
      const nearest = point || (selected === name && place?.p);
      const interior = stage.bookmark().inside;
      const matching = spots.filter(s => s.inside === interior);
      const candidates = !nearest && matching.length ? matching : spots;
      const next = candidates[stage.closest(candidates, nearest)];
      if (next && (point || (auto && (name !== selected || !overview)))) {
        overview ??= stage.bookmark();
        stage.focus(next);
      }
      selected = name;
      place = next;
      return { points:spots.map(s => s.p), index:spots.indexOf(next) };
    },
    cancelPictures() { pictures++; },
    async thumbnails(name, options, add) {
      const ticket = ++pictures;
      if (!place || !data || !name) return;
      const snapshot = data;
      const frame = stage.composition(place);
      const valid = () => ticket === pictures && !signal.aborted;
      const variable = resolve(name);
      for (const value of options) {
        if (!valid()) return;
        const args = {...snapshot, setvars:{...snapshot.setvars, [name]:value}};
        const state = await invoke('sample', args);
        if (!valid()) return;
        if (variable.matrix) await invoke('preview', args);
        const src = await stage.thumbnail(state, frame, variable.matrix, valid);
        if (valid() && src) add(value, src);
        await new Promise(resolve => requestAnimationFrame(resolve));
      }
    },
  };
}
