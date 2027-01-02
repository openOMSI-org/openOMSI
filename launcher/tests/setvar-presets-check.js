import { html, render } from '../ui/vendor/preact-htm.js';
import { SetvarStudio } from '../ui/js/preview-setvars.js';

export async function checkSetvarPresets() {
  const root = document.createElement('div');
  const bus = {file:crypto.randomUUID() + '.bus', paints:['A','B'], server_only:true,
    variables:[{name:'seat', values:[]}]};
  const key = paint => 'studio-presets:' + JSON.stringify([bus.file,paint]);
  const open = (paint, seat) => render(html`<${SetvarStudio} bus=${bus}
    choice=${{paint, setvars:{seat}}} />`, root);
  const input = () => root.querySelector('.ss-menu input');
  const type = async name => {
    input().value = name;
    input().dispatchEvent(new Event('input'));
    await Promise.resolve();
  };
  const settled = async () => {
    if (navigator.locks) await navigator.locks.request(key('B'), () => {});
    await Promise.resolve();
  };
  const save = async () => { input().nextElementSibling.click(); await settled(); };
  const preset = (name, seat = '0') => ({name, values:{seat}});
  const expect = (paint, list) => {
    const names = [...root.querySelectorAll('.ss-menu div > button:first-child:not(:only-child)')];
    if (JSON.stringify(names.map(b => b.textContent)) !== JSON.stringify(list.map(p => p.name))
        || localStorage.getItem(key(paint)) !== JSON.stringify(list)) {
      throw Error('Incorrect Setvar presets for livery ' + paint);
    }
  };
  const a = [preset('a1')], b = [preset('b1'),preset('b2')];
  const write = Storage.prototype.setItem;
  const read = Storage.prototype.getItem;
  try {
    localStorage.setItem(key('A'),JSON.stringify(a));
    localStorage.setItem(key('B'),JSON.stringify(b));
    open('A','1');
    root.querySelector('footer button:last-child').click();
    await Promise.resolve();
    expect('A',a);
    await type('unfinished');
    open('B','2');
    expect('B',b);
    if (input().value) throw Error('Preset name carried over from A');
    await type('x');
    await save();
    expect('B',[preset('x','2'),...b]);
    open('B','3');
    await type('x');
    await save();
    expect('B',[preset('x','3'),...b]);
    root.querySelector('.ss-menu div > button:first-child:not(:only-child)').nextElementSibling.click();
    await settled();
    expect('B',b);
    localStorage.setItem(key('B'),JSON.stringify([...b,preset('external')]));
    await type('local');
    await save();
    expect('B',[preset('local','3'),...b,preset('external')]);
    localStorage.setItem(key('B'),JSON.stringify([preset('local','4'),...b]));
    await type('local');
    await save();
    expect('B',[preset('local','4'),...b]);
    if (!root.querySelector('[role=alert]')) throw Error('Concurrent overwrite was not rejected');
    localStorage.setItem(key('B'),JSON.stringify(b));
    open('A','1');
    Storage.prototype.getItem = function(k) {
      if (k === key('B')) throw Error('Storage unavailable');
      return read.call(this,k);
    };
    open('B','3');
    Storage.prototype.getItem = read;
    await type('blocked');
    await save();
    if (!root.querySelector('[role=alert]') || localStorage.getItem(key('B')) !== JSON.stringify(b))
      throw Error('Read error caused data loss');
    open('A','1');
    open('B','3');
    await type('retry');
    for (const invalid of ['[broken', '[{"name":"partial"}]']) {
      localStorage.setItem(key('B'), invalid);
      await save();
      if (!root.querySelector('[role=alert]') || localStorage.getItem(key('B')) !== invalid)
        throw Error('Invalid data overwritten');
    }
    localStorage.setItem(key('B'),JSON.stringify(b));
    Storage.prototype.setItem = function(k,v) {
      if (k === key('B')) throw new Error('Storage full');
      return write.call(this,k,v);
    };
    await save();
    expect('B',b);
    if (!root.querySelector('[role=alert]') || input().value !== 'retry') throw Error('Failed save lost draft');
    open('A','1');
    expect('A',a);
    if (root.querySelector('[role=alert]')) throw Error('Storage warning carried over from B');
  } finally {
    Storage.prototype.getItem = read;
    Storage.prototype.setItem = write;
    render(null,root);
    localStorage.removeItem(key('A'));
    localStorage.removeItem(key('B'));
  }
}
