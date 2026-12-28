import test from 'node:test';
import assert from 'node:assert/strict';
import { Locator } from '../ui/js/studio/focus.js';
import { Vector3 } from '../ui/js/studio/vendor/three.module.min.js';

const model = {bus:{}, meshes:[], bounds:[[-1.25,0,-6],[1.25,3,6]]};
const spot = z => ({ p:[1.2,1,z], box:[[1.15,.8,z-.2],[1.25,1.2,z+.2]], normal:[1,0,0], ids:[] });

test('the clicked instance wins even when a different wheel is closer', () => {
  const locator = new Locator(model, []);
  const state = {anchors:{caps:{inside:false, spots:[spot(-3),spot(3)]}}};
  const places = locator.locations({name:'caps'},state);
  const index = locator.closest(places, new Vector3(2,1,-3), new Vector3(1.2,1,3));
  assert.equal(index, 1);
  for (const [aspect, thumb] of [[16/9,false],[.6,false],[352/220,true]]) {
    const frame = locator.frame(places[index], aspect, 0, true, thumb);
    assert.ok(frame.target.distanceTo(places[index].p) < .5);
    assert.ok(frame.pos.x > model.bounds[1][0]);
    assert.ok(Number.isFinite(frame.fov));
  }
});

test('interior seat rows focus a local section and unknown variables have no fake location', () => {
  const locator = new Locator(model, []);
  const row = {p:[0,1,0], box:[[-1,.4,-4],[1,2,4]], ids:[]};
  const state = {anchors:{seat:{inside:true, spots:[row]}}};
  const [place] = locator.locations({name:'seat'},state);
  assert.equal(place.inside,true);
  assert.ok(place.box.max.z - place.box.min.z < 2);
  assert.deepEqual(locator.locations({name:'fuel'},state),[]);
});

test('shared door controls frame the exterior button from outside and the cabin button from inside', () => {
  const meshes = [{file:'Int/CG_1_STOP.o3d'}, {file:'Int/CG_Ext_1.o3d'}];
  const locator = new Locator({...model,meshes}, []);
  const spots = [{...spot(-3),ids:[0],p:[.5,1,-3],box:[[.45,.9,-3.1],[.55,1.1,-2.9]]},
    {...spot(-3),ids:[1]}];
  const [cabin, outside] = locator.locations({name:'buttons'}, {anchors:{buttons:{inside:true,spots}}});
  assert.equal(cabin.inside,true);
  assert.equal(outside.inside,false);
  assert.ok(locator.frame(cabin,1.5).pos.x < 1.25);
  assert.ok(locator.frame(outside,1.5).pos.x > 1.25);
});

test('changing display variables keeps the clicked side and fits a narrow viewport', () => {
  const locator = new Locator(model, []);
  const spots = [spot(-3),spot(3)];
  const places = locator.locations({name:'matrix',matrix:true},{anchors:{matrix:{inside:false,spots}}});
  places[0].frontDisplay = true;
  const eye = new Vector3(4,1,-3);
  assert.equal(locator.closest(places,eye),0);
  assert.equal(locator.closest(places,eye,places[1].p),1);
  const frame = locator.frame(places[1],.3);
  assert.ok(frame.pos.distanceTo(frame.target) * Math.tan(frame.fov*Math.PI/360) * .3 > .2);
});
