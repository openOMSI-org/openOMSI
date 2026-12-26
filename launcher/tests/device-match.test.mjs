import assert from 'node:assert/strict';
import test from 'node:test';
import { findConnected, findDevice, namesMatch } from '../ui/js/pages/device-match.js';

const NAME = 'Thrustmaster T300RS';
const A = { name: NAME, guid: '{AAAA-0001}' };
const B = { name: NAME, guid: '{BBBB-0002}' };

test('two same-name devices with their own GUIDs stay apart (#1856)', () => {
  // A is configured, only B is connected: A is not shown connected to B, and B is offered as a
  // device of its own instead of being taken for A
  assert.equal(findConnected([B], A.name, A.guid), undefined);
  assert.equal(findDevice([A], B.name, B.guid), undefined);

  // both connected: each finds its own, whatever the order
  assert.equal(findConnected([B, A], A.name, A.guid), A);
  assert.equal(findConnected([A, B], B.name, B.guid), B);
  assert.equal(findDevice([B, A], A.name, A.guid.toLowerCase()), A);
});

test('a configured device unplugged and plugged back in is found again by its GUID', () => {
  const configured = [A];
  assert.equal(findConnected([A, B], A.name, A.guid), A);
  // A unplugged: B is not shown in its place
  assert.equal(findConnected([B], A.name, A.guid), undefined);
  assert.equal(findDevice(configured, B.name, B.guid), undefined);
  // A back (another order in the list)
  assert.equal(findConnected([B, A], A.name, A.guid), A);
  assert.equal(findDevice(configured, A.name, A.guid), A);
});

test('entries without a GUID still match by name', () => {
  const legacy = { name: NAME };
  // a device saved before GUIDs takes the connected one of its name
  assert.equal(findConnected([B], legacy.name, legacy.guid), B);
  assert.equal(findDevice([legacy], B.name, B.guid), legacy);
  // a backend that reports no GUID
  assert.equal(findConnected([legacy], A.name, A.guid), legacy);
  assert.equal(findDevice([A], NAME, undefined), A);
  // the loose name match is kept for them
  assert.ok(namesMatch('Thrustmaster T300RS Racing Wheel', NAME));
  assert.equal(findConnected([{ name: 'Thrustmaster T300RS Racing Wheel' }], NAME, A.guid)?.name, 'Thrustmaster T300RS Racing Wheel');
});
