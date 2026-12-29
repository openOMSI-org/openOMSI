// Exercise the actual trip picker and the duty sent to the game.
import assert from 'node:assert/strict';
import test from 'node:test';

globalThis.window = globalThis.window || {};
globalThis.requestAnimationFrame = globalThis.requestAnimationFrame || (() => 0);
const { CHOICE_DEFAULTS, choose, duty, pickedTrip } = await import('../ui/js/data.js');
const { S } = await import('../ui/js/store.js');

function pickedDuty() {
  S.choice = {
    ...CHOICE_DEFAULTS,
    map: 'maps/Test/global.cfg',
    bus: 'vehicles/Test.bus',
    line: '5',
    tour: '2',
    time: 10 * 60,
    start_trip: ['5', '2', 3, 10 * 60],
    season: 'auto',
    lan_mode: 'off',
  };
  S.lines = {
    key: 'maps/Test/global.cfg|1989-05-30',
    list: [{ name: '5', tours: [{ id: '2', number: '2', trips: [] }] }],
  };
  S.depot = [];
}

const { pickTrip } = await import('../ui/js/pages/drive.js');

function setup(minutes, date = '2024-01-01') {
  pickedDuty();
  S.choice.date = date;
  S.choice.start_trip = null;
  S.settings = { trip_prep_minutes: minutes };
  return S.lines.list[0].tours[0];
}

const pick = (minute, index = 7) => pickTrip({ index, departure: minute * 60 });

test('only explicit picks suggest a start and never change the timetable', async () => {
  const tour = setup(undefined);
  tour.trips = [{ index: 7, departure: 43200 }];
  pickTrip(tour.trips[0]);
  assert.equal((await duty()).time, '11:58');
  pickTrip(tour.trips[0]);
  assert.equal(S.choice.time, 718);
  assert.equal(tour.trips[0].departure, 43200);
  S.settings.trip_prep_minutes = 5;
  pick(720);
  assert.equal(S.choice.time, 715);
  choose({ time: 700 });
  const d = await duty();
  assert.equal(d.time, '11:40');
  assert.equal(d.trip, '7');
  assert.equal(d.tour, '2');
  pick(750, 8);
  assert.equal(S.choice.time, 745);
  assert.equal(pickedTrip(), 8);
});

test('clock ownership and invalid settings', () => {
  for (const [value, expected] of [[-1, 720], [99, 690], ['bad', 718], [null, 718]]) {
    setup(value);
    pick(720);
    assert.equal(S.choice.time, expected);
  }
  setup(30);
  S.settings.use_real_time = true;
  pick(720);
  assert.equal(S.choice.time, 600);
  assert.equal(pickedTrip(), 7);
});

for (const [departure, prep, start, previous] of [
  [0, 0, 0], [0, 1, 1439, true], [0, 2, 1438, true], [1, 2, 1439, true],
  [2, 2, 0], [3, 5, 1438, true], [10, 15, 1435, true], [29, 30, 1439, true],
  [30, 30, 0], [31, 30, 1], [1439, 30, 1409], [1440, 2, 1438, true],
  [1441, 2, 1439, true], [1445, 10, 1435, true], [1470, 30, 0],
  [1500, 2, 58], [1575, 2, 133], [1653, 2, 211],
]) {
  test('departure ' + departure + ' with ' + prep + ' minutes', async () => {
    setup(prep).from_yesterday = true;
    pick(departure);
    pick(departure);
    assert.equal(S.choice.time, start);
    const d = await duty();
    assert.equal(d.date, previous ? '2023-12-31' : '2024-01-01');
    assert.equal(d.trip, '7');
    assert.equal(d.tour, '2');
  });
}

test('calendar boundaries and incompatible timetables', () => {
  for (const [day, before] of [['2024-03-01', '2024-02-29'], ['2023-03-01', '2023-02-28'],
    ['2024-03-31', '2024-03-30'], ['2024-10-27', '2024-10-26'], ['2024-06-01', '2024-05-31']]) {
    setup(30, day);
    pick(26);
    assert.equal(S.choice.date, before);
    pick(90);
    assert.equal(S.choice.date, day);
    assert.equal(S.choice.time, 60);
  }
  setup(30, '1991-06-02').prep_previous = false;
  pick(26);
  assert.equal(S.choice.date, '1991-06-02');
  assert.equal(S.choice.time, 0);
  assert.equal(S.settings.trip_prep_minutes, 30);
  assert.equal(pickedTrip(), 7);
});

test('real date, synchronized clock and a joining client', () => {
  setup(30);
  S.settings.use_real_date = true;
  pick(10);
  assert.equal(S.choice.time, 0);
  assert.equal(S.choice.date, '2024-01-01');
  setup(30);
  S.settings.time_sync = true;
  pick(720);
  assert.equal(S.choice.time, 600);
  setup(30);
  S.choice.lan_mode = 'join';
  pick(720);
  assert.equal(S.choice.time, 600);
});

test('a late duty running tonight but not yesterday', () => {
  setup(2, '2024-12-31').from_yesterday = false;
  pick(1500);
  assert.equal(S.choice.time, 58);
  assert.equal(S.choice.date, '2025-01-01');
  pick(1441);
  assert.equal(S.choice.date, '2024-12-31');
  assert.equal(S.choice.time, 1439);
  setup(0).from_yesterday = false;
  pick(1500);
  assert.equal(S.choice.date, '2024-01-01');
  assert.equal(S.choice.time, 60);
});

test('an incompatible midnight leaves the departure intact', () => {
  setup(30).prep_previous = false;
  pick(0);
  assert.equal(S.choice.date, '2024-01-01');
  assert.equal(S.choice.time, 0);
  assert.equal(pickedTrip(), 7);
  assert.equal(S.settings.trip_prep_minutes, 30);
});

test('another pick clears only the obsolete preparation warning', () => {
  const tour = setup(30, '1991-06-02');
  S.toasts = [{ id: -1, text: 'unrelated' }];
  tour.prep_previous = false;
  pick(26);
  assert.equal(S.toasts.length, 2);
  pick(120, 8);
  assert.equal(S.choice.time, 90);
  assert.equal(S.settings.trip_prep_minutes, 30);
  assert.deepEqual(S.toasts.map(x => x.text), ['unrelated']);
});

test('zero preparation keeps a later manual edit and truncates seconds', async () => {
  setup(0);
  pickTrip({ index: 7, departure: 43259 });
  assert.equal(S.choice.time, 720);
  choose({ time: 700 });
  const d = await duty();
  assert.equal(d.time, '11:40');
  assert.equal(d.trip, '7');
});
