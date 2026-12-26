// AI Lists: reading, saving and resetting one map's lists. Kept apart from the page (no
// browser parts) so that the order of the answers can be tested: an answer that is not for the
// latest request is dropped, and nothing is edited while a save or a reset is under way (its
// answer would replace the edits made in the meantime).

const clone = (x) => JSON.parse(JSON.stringify(x));

/** Whether the lists unsaved changes were made on differ from what was read. */
export const dirty = (a) => JSON.stringify(a.groups) !== JSON.stringify(a.saved) || JSON.stringify(a.rules) !== JSON.stringify(a.savedRules);

/** What a reading is of: the map, the date and the layer edited (#3523: empty for the map on every
 * date, else a scenario of its Chrono folder). */
const keyOf = (map, date, layer = '') => (layer ? `${map}|${date}|${layer}` : `${map}|${date}`);

/** Whether the lists of `map` on `date` are to be read now: they are not already read or being read,
 * no save is under way, and there are no unsaved changes (a date changed on the Drive page must not
 * replace them: the lists stay those of the date they were read on, the one a save compares with). */
export const shouldRead = (a, map, date, layer = '') => !!map && a.loaded !== keyOf(map, date, layer) && a.loading !== keyOf(map, date, layer) && !a.busy && !dirty(a);

/** The layer to read for `map` on `date`: the scenario chosen stays chosen on the same map and date;
 * on another map or date (the Drive page's date changed) the map's, since the scenario may not run then. */
export const layerFor = (a, map, date) => (map === a.map && date === a.date ? a.layer || '' : '');

/** The depot buses ticked to be given one paint (#4020): `{ group, type, rows }`, rows of one
 * type of one depot (they share its repaints, so a paint chosen exists for all of them), or null.
 * Ticking a bus of another type or depot starts a new selection there; the last one unticked
 * leaves none. */
export function tickRow(ticked, group, type, row) {
  if (!ticked || ticked.group !== group || ticked.type !== type) return { group, type, rows: [row] };
  const rows = ticked.rows.includes(row) ? ticked.rows.filter((r) => r !== row) : [...ticked.rows, row].sort((a, b) => a - b);
  return rows.length ? { group, type, rows } : null;
}

/** "Select all" of a type of `count` buses: all of them ticked, or none when all already are. */
export function tickAll(ticked, group, type, count) {
  const all = !!ticked && ticked.group === group && ticked.type === type && ticked.rows.length === count;
  return all || !count ? null : { group, type, rows: [...Array(count).keys()] };
}

/** The rows ticked of a type's `entries` given `paint` ('' their own), the others as they are. */
export function paintRows(entries, rows, paint) {
  for (const r of rows) if (entries[r]) entries[r].paint = paint;
}

const groupKey = (g) => `${g.depot ? 'd' : 'c'}:${String(g.name).trim().toLowerCase()}`;

/** What a profile keeps of the lists edited (#4257): the groups that differ from the map's own and
 * the line rules. */
export function profileOf(a) {
  const own = new Map(a.data.defaults.map((g) => [groupKey(g), JSON.stringify(g)]));
  return clone({ groups: a.groups.filter((g) => own.get(groupKey(g)) !== JSON.stringify(g)), rules: a.rules });
}

/** The lists edited as `profile` has them: the map's own groups with the profile's in their place.
 * A group the map does not have on this date or in this scenario is left out. */
export function withProfile(a, profile) {
  const kept = new Map(profile.groups.map((g) => [groupKey(g), g]));
  return clone({ groups: a.data.defaults.map((g) => kept.get(groupKey(g)) || g), rules: profile.rules });
}

/** `v` as text, the same however it was written: the launcher's core sends its numbers as 32 bit ones
 * (0.8 comes back as 0.800000011920929) and what is left out as null or ''. */
function plain(v) {
  return JSON.stringify(v, (_, x) => {
    if (typeof x === 'number') return Math.fround(x);
    if (!x || typeof x !== 'object' || Array.isArray(x)) return x;
    return Object.fromEntries(Object.entries(x).filter(([, y]) => y !== null && y !== undefined && y !== '').sort(([m], [n]) => (m < n ? -1 : 1)));
  });
}

/** The name of the profile the lists edited are those of, or null. */
export function profileShown(a, profiles) {
  const now = plain([a.groups, a.rules]);
  const is = (p) => {
    const { groups, rules } = withProfile(a, p);
    return plain([groups, rules]) === now;
  };
  return Object.keys(profiles).find((n) => is(profiles[n])) ?? null;
}

/** `io`: `call(cmd, args)`, `get()` the page's state, `up(patch)` to change it, `toast(text, kind)`
 * and `t(text)`. */
export function listsModel({ call, get, up, toast, t }) {
  let latest = 0;

  async function read(map, date, layer = '') {
    const mine = ++latest;
    const key = keyOf(map, date, layer);
    up({ map, layer, loaded: null, loading: key, data: null, error: null });
    try {
      const data = await call('ai_lists', { map, date, layer });
      if (mine !== latest) return;
      const groups = data.groups.map(({ random, modified, ...g }) => g);
      const rules = data.lines.filter((l) => l.rule).map((l) => l.rule);
      up({ loaded: key, loading: null, data, groups: clone(groups), saved: clone(groups), rules: clone(rules), savedRules: clone(rules), pick: null, ticked: null });
    } catch (e) {
      if (mine !== latest) return;
      up({ loaded: key, loading: null, error: String(e.message || e) });
    }
  }

  /** Run `command` for the map shown, then read it again; edits wait until it is done. */
  async function work(command, args, done) {
    const a = get();
    if (a.busy) return;
    up({ busy: true });
    try {
      const r = await call(command, args(a));
      toast(done(r), 'ok');
      await read(a.map, a.date, a.layer || '');
    } catch (e) {
      toast(String(e.message || e), 'error');
    }
    up({ busy: false });
  }

  const save = () =>
    work(
      'ai_lists_save',
      (a) => ({ map: a.map, date: a.date, layer: a.layer || '', groups: a.groups, rules: a.rules }),
      (r) => (r.groups + r.rules > 0 ? t('Saved. The next game you start uses these lists.') : t('Saved: the map has its own lists again.')),
    );

  const reset = () =>
    work(
      'ai_lists_reset',
      (a) => ({ map: a.map, layer: a.layer || '' }),
      () => (get().layer ? t('The scenario has the lists of the map again.') : t('The map has its own lists again.')),
    );

  /** A change made by the player: refused while a save or a reset is under way. */
  const change = (patch) => {
    if (get().busy) return false;
    up(typeof patch === 'function' ? patch(get()) : patch);
    return true;
  };

  return { read, save, reset, change };
}
