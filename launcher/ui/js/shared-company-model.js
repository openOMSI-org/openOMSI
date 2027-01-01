// What the pages of a company with several players work out by themselves.

import { fitBuses } from './career-model.js';

/** What is new, and its icon. */
export const NOTICES = {
  duty: ['{who} gave you a shift on line {about}', 'calendar'],
  offer: ['{who} cannot drive line {about}. Who takes it?', 'help'],
  asks: ['{who} asks to join', 'users'],
  accepted: ['You are a member now', 'check'],
  note: ['{who}: {about}', 'info'],
};

/** What was done in a company (`crates/omsi-campaign/src/news.rs`). */
export const EVENTS = {
  join: '{name} joined', accept: '{name} let {member} in', leave: 'Somebody left the company', exclude: '{name} removed a member',
  set_role: '{member} has a new role: {about} ({name})', hand_over: '{name} handed the company over to {member}', drove: '{name} drove on line {about} (trips: {n})',
  buy_bus: '{name} bought a bus: {about}', sell_bus: '{name} sold a bus: {about}', service: '{name} had {about} worked on',
  hire: '{name} hired {about}', dismiss: '{name} let {about} go', sign: '{name} took on line {about}', give_up: '{name} gave up line {about}', build: '{name} had the depot extended',
  take_over: '{name} took over a shift on line {about} from {member}', target: '{name} set a weekly target (trips: {n})', share: "{name} changed the drivers' share to {n} %", bonus: '{name} reached the weekly target',
};

// (what a newer service tells is left out)
export const eventKey = (what) => (Object.hasOwn(EVENTS, what) ? EVENTS[what] : null);
export const noticeKey = (kind) => NOTICES[kind][0];

export const noteRights = (role, own) => roleMay(role, 'plan') || (own && role !== 'trainee');

/** The roles a member with this role may give. */
export const roleChoices = (mine) => (mine === 'director' ? ['director', 'dispatcher', 'workshop', 'driver', 'trainee'] : []);

const LETTERS = 'abcdefghjkmnpqrstuvwxyz23456789';

/** An invitation nobody can guess (about 79 bits). */
export function newCode(random = (bytes) => crypto.getRandomValues(bytes)) {
  let code = '';
  while (code.length < 16) {
    for (const b of random(new Uint8Array(32))) if (b < 248 && code.length < 16) code += LETTERS[b % 31];
  }
  return code;
}

const RIGHTS = { service: ['director', 'dispatcher', 'workshop'], sign_bus: ['director', 'dispatcher', 'workshop'], refuel: ['director', 'dispatcher', 'workshop', 'driver', 'trainee'], assign: ['director', 'dispatcher'], plan: ['director', 'dispatcher'] };

/** What the service lets a role do (`Role::may` in crates/omsi-campaign), so that no button is shown in vain. */
export const roleMay = (role, what) => (RIGHTS[what] || ['director']).includes(role);

const ORDERS = {
  buy: ['buy_bus', 'lot'], sell: ['sell_bus', 'bus'], service: ['service', 'bus'], hire: ['hire', 'driver'], dismiss: ['dismiss', 'driver'],
  assign: ['assign', 'driver'], care: ['care', 'driver'], sign_bus: ['sign_bus', 'bus'], sign: ['sign', 'offer'], give_up: ['give_up', 'contract'], bid: ['bid', 'tender'], build: ['build', 'site'],
};

/** What is done in the office of a career, as an order to a shared company. */
export function orderOf(op, { id = '', paint, ...rest }) {
  if (!ORDERS[op]) return { do: op, ...rest };
  const [name, of] = ORDERS[op];
  return { do: name, ...(op === 'build' && { name: '' }), ...(op === 'sign_bus' && { paint }), ...rest, [of]: id };
}

export const daysAfter = (day, n) => new Date(Date.parse(day) + n * 86400000).toISOString().slice(0, 10);

/** 0 is Monday. */
export const weekdayOf = (day) => (new Date(Date.parse(day)).getUTCDay() + 6) % 7;

/** The office opens once a week, from Monday on. */
export const officeOpen = (company, today) => company.opened === daysAfter(today, -weekdayOf(today));

/** The maps the company drives on and the player has: where a room can be opened or joined. */
export function roomMaps(company, rooms, installed) {
  const all = [...rooms.map((r) => r.map), ...company.firm.contracts.map((c) => c.map), ...company.lines.map((l) => l.map)].map(plain);
  return installed.filter((file) => all.includes(plain(file))).map((file) => ({ file, room: rooms.find((r) => plain(r.map) === plain(file)) }));
}

const plain = (text) => text.replace(/\\/g, '/').trim().toLowerCase();
export const sameLine = (a, b) => plain(a.map) === plain(b.map) && plain(a.line) === plain(b.line);

/** The board of a line on a day: the trips somebody has, and those of the timetable still free. */
export function boardRows(shifts, board, date, contract) {
  const held = board.filter((d) => d.date === date && sameLine(d.shift, contract));
  const upTo = (n) => Array.from({ length: n }, (_, k) => k);
  const places = ({ state, trips, driven, shift: h }) => (state !== 'done' ? upTo(h.trips) : driven?.length ? driven : upTo(trips)).map((k) => h.first + k);
  const taken = (s) => held.some((d) => d.state !== 'missed' && d.shift.tour === s.tour.trim() && places(d).some((n) => n >= s.first && n < s.first + s.trips));
  return [...shifts.filter((s) => !taken(s)).map((shift) => ({ shift })), ...held.map((duty) => ({ shift: duty.shift, duty }))].sort((a, b) => a.shift.start - b.shift.start);
}

/** The duty that is being driven with a bus of the company. */
export const outWith = (board, bus) => board.find((d) => d.state === 'driving' && d.bus === bus);

/** The buses a member can take now: in order, at home and no hired driver's. */
export const busesAtHome = (firm, board, today) => fitBuses(firm, today).filter((b) => !outWith(board, b.id) && !firm.staff.some((s) => s.bus === b.id));

/** What a member still has to drive, the next one first. */
export const openDuties = (board, member) => board.filter((d) => d.member === member && ['reserved', 'driving'].includes(d.state))
  .sort((a, b) => a.date.localeCompare(b.date) || a.shift.start - b.shift.start);

/** Who takes a shift its driver cannot drive: those of the others, the next one first. */
export const offeredDuties = (board, member) => board.filter((d) => d.offered && d.state === 'reserved' && d.member !== member)
  .sort((a, b) => a.date.localeCompare(b.date) || a.shift.start - b.shift.start);

export const mondayOf = (day) => daysAfter(day, -weekdayOf(day));

/** This week and those somebody drove in, the newest first. */
export const weeksOf = (members, today) => [...new Set([mondayOf(today), ...members.flatMap((m) => (m.weeks || []).map((w) => w.from))])].sort().reverse();

/** The members who drove in a week, the best first: by `trips`, `metres` or `mark`. Equal ones share a place. */
export function ranking(members, week, by = 'trips') {
  const rows = members.flatMap((m) => (m.weeks || []).filter((w) => w.from === week && w.trips > 0).map((w) => ({ id: m.id, name: m.name, ...w })));
  rows.sort((a, b) => b[by] - a[by] || a.name.localeCompare(b.name));
  return rows.map((r) => ({ ...r, place: rows.findIndex((x) => x[by] === r[by]) + 1 }));
}

/** The folder of a bus, to look for it where its author said nothing. */
export const folderOf = (bus) => bus.replace(/\\/g, '/').split('/').slice(-2, -1)[0] || '';
