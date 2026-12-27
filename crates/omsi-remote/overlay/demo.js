// A drive that never ends, for the preview: the overlay lives without a bus on the road.

export const SAMPLES = {
  crash: { force: '136 kJ', speed: '42 km/h' },
  brake: { passengers: '23', speed: '38 km/h' },
  ontime: { stop: 'Market Square' },
  player: { players: '5' },
  done: { score: '94 %', grade: 'First class' },
};

const STOPS = [
  ['Central Station', '14:39'], ['Market Square', '14:41'], ['Town Hall', '14:43'], ['Riverside Park', '14:46'],
  ['University', '14:48'], ['Museum Street', '14:51'], ['Harbour', '14:53'], ['Airport', '14:58'],
];
const LEG = 10;
const HALT = 3;
const TICK = 0.2;

export function demo(overlay, bar) {
  const g = {
    bus: 'City Bus 12 m', map: 'Test track', passengers: 23, served: 12, ontime: 11, crashes: 0,
    braking: 3, tickets: 42, driven: '18.4 km', driving: 94, players: 4, code: 'OPENOMSI-K7M4', detailed: true,
  };
  let [next, t, delay, trip] = [2, 0, -39, 0];
  const start = () => overlay.setTrip({ key: `demo${trip}`, line: '92', terminus: 'Airport', stops: STOPS });
  const step = () => {
    t += TICK;
    if (t >= LEG + HALT) {
      t = 0;
      g.served += 1;
      if (next % 3) g.ontime += 1;
      g.passengers += [4, -7, 6, -2, 9, -5][next % 6];
      delay += [14, -22, 9][next % 3];
      g.tickets += 2;
      next += 1;
      if (next >= STOPS.length) {
        next = 1;
        trip += 1;
        start();
      }
    }
    const metres = Math.max(0, 620 * (1 - t / LEG));
    const at = t >= LEG;
    overlay.setState({
      ...g,
      ...bar(),
      run: { next, at, metres, distance: `${Math.max(10, Math.round(metres / 10) * 10)} m`, delay: delay + Math.floor(t / 3) },
    });
  };
  start();
  step();
  const timer = setInterval(step, TICK * 1000);
  return () => clearInterval(timer);
}
