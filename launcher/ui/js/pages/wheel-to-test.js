// Which connected wheel the launcher offers the direction test for, without the page.

import { deviceKey, findConnected, findDevice, namesMatch } from './device-match.js';
import { untestedWheel } from './controller-model.js';

/** The first wheel with no saved direction, as the Controls page knows it (`key`), or null.
 * `later`: the keys of the wheels put off. */
export function wheelToTest(live, devices, settings, later) {
  const off = (settings?.ctrl_off || '').split('|').filter(Boolean);
  for (const c of live) {
    const d = findDevice(devices, c.name, c.guid);
    if (!untestedWheel(d, c, settings) || off.some((n) => namesMatch(n, c.name))) continue;
    const name = d?.name ?? c.name;
    const key = deviceKey(name, d ? d.guid || findConnected(live, d.name, d.guid)?.guid : c.guid);
    if (!later.includes(key)) return { name, key };
  }
  return null;
}
