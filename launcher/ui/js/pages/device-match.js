// Which configured controller a connected one is, and the other way round (#1856): by GUID
// when both sides have one, so two devices with the same name stay apart; by name only for a
// side that has none (an entry saved before GUIDs, or a backend that reports none).

const norm = (s) => (s || '').toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');

export function namesMatch(a, b) {
  const [x, y] = [norm(a), norm(b)];
  return !!x && (x === y || x.includes(y) || y.includes(x));
}

export const sameGuid = (a, b) => !!a && !!b && a.trim().toLowerCase() === b.trim().toLowerCase();

// one device among others of its name: what a page remembers it by
export const deviceKey = (name, guid) => (guid ? `${name}\0${guid.trim().toLowerCase()}` : name);

// the saved device `d` is the one with this name and GUID (exactly: for editing and removing it)
export const sameTarget = (d, name, guid) => (guid ? sameGuid(d.guid, guid) : !d.guid && d.name === name);

// a press from a device (its name, and its GUID when it has one) is meant for this name and GUID
export const pressFor = (name, guid, pName, pGuid) => (guid && pGuid ? sameGuid(guid, pGuid) : namesMatch(name, pName));

// The entry of `list` that is the device `name`/`guid`: the one with its GUID, else by name, but
// never one that has a GUID of its own when `guid` is given (that is another device).
export function findMatch(list, name, guid) {
  const byName = (x) => !(guid && x.guid);
  return (guid && list.find((x) => sameGuid(x.guid, guid))) || list.find((x) => byName(x) && x.name === name) || list.find((x) => byName(x) && namesMatch(x.name, name));
}

// the connected device of a saved one, and the saved device of a connected one
export const findConnected = findMatch;
export const findDevice = findMatch;
