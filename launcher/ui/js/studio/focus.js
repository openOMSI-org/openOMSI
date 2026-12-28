import { Box3, MathUtils, Matrix3, Raycaster, Sphere, Vector3 } from './vendor/three.module.min.js';
const V = Vector3,
  up = new V(0, 1, 0),
  { clamp, degToRad } = MathUtils;
const mid = (b) => b.getCenter(new V()),
  size = (b) => b.getSize(new V());
const span = (b) => size(b).length();
const doorName = /doortype|door_type|ist_sst|sst_ist|vis_tueren/i;
const boardPos = /pos_(left|right|rear|front)/i;
const seatName = /(?:^|_)seats?(?:_|$)|sitztyp|vis_sitze|gardine|curtain|teppich|carpet|gepaeckablage|luggage|rack/i;
const roofName = /dachluk|roof_|ac_type|ac_service|klima_variante|klimaanlage|cng_tank|schriftzug_dach/i;

// A buffer contains the vertices of every material on the O3D object. Only
// indexed triangles of this draw call belong in its bounds and camera samples.
export function indexBounds(geo) {
  const pos = geo.attributes.position,
    index = geo.index.array,
    v = new V();
  const box = new Box3();
  for (const id of index) box.expandByPoint(v.fromBufferAttribute(pos, id));
  geo.boundingBox = box;
  geo.boundingSphere = box.getBoundingSphere(new Sphere());
  return box;
}

function sample(mesh, box) {
  const {
    index,
    attributes: { position },
  } = mesh.geometry;
  const out = [],
    p = new V(),
    v = new V();
  const pad = box.clone().expandByScalar(0.03);
  const step = Math.max(3, 3 * Math.floor(index.count / 72));
  for (let j = 0; j < index.count; j += step) {
    p.set(0, 0, 0);
    for (let k = 0; k < 3; k++) p.add(v.fromBufferAttribute(position, index.array[j + k]));
    p.multiplyScalar(1 / 3).applyMatrix4(mesh.matrixWorld);
    if (pad.containsPoint(p)) out.push(p.clone());
  }
  return out;
}

// Compute the area-weighted outward surface normal of target triangles inside `box`.
function surfaceNormal(meshes, box) {
  const acc = new V(),
    a = new V(),
    b = new V(),
    c = new V(),
    ab = new V(),
    ac = new V(),
    n = new V(),
    ctr = new V(),
    nmat = new Matrix3();
  const pad = box.clone().expandByScalar(0.03);
  for (const mesh of meshes) {
    const {
      index,
      attributes: { position },
    } = mesh.geometry;
    nmat.getNormalMatrix(mesh.matrixWorld);
    const step = Math.max(3, 3 * Math.floor(index.count / 90));
    for (let j = 0; j < index.count; j += step) {
      a.fromBufferAttribute(position, index.array[j]).applyMatrix4(mesh.matrixWorld);
      b.fromBufferAttribute(position, index.array[j + 1]).applyMatrix4(mesh.matrixWorld);
      c.fromBufferAttribute(position, index.array[j + 2]).applyMatrix4(mesh.matrixWorld);
      ctr.copy(a).add(b).add(c).multiplyScalar(1 / 3);
      if (!pad.containsPoint(ctr)) continue;
      ab.subVectors(b, a);
      ac.subVectors(c, a);
      n.crossVectors(ab, ac);
      acc.add(n);
    }
  }
  return acc.lengthSq() > 1e-8 ? acc.normalize() : null;
}

// Recursively split disconnected islands along z, x, and y so paired left/right
// or front/rear subparts never stay merged across the bus centerline.
function splitAxis(mesh, box, axis) {
  const len = box.max[axis] - box.min[axis];
  if (len < 0.42) return [box];
  const {
    index,
    attributes: { position },
  } = mesh.geometry;
  const bins = Array.from({ length: Math.min(180, Math.ceil(len / 0.06)) }, () => new Box3());
  const v = new V(),
    t = [new V(), new V(), new V()];
  const pad = box.clone().expandByScalar(0.01);
  for (let j = 0; j < index.count; j += 3) {
    let insideBox = false;
    for (let k = 0; k < 3; k++) {
      t[k].fromBufferAttribute(position, index.array[j + k]);
      if (pad.containsPoint(t[k])) insideBox = true;
    }
    if (!insideBox) continue;
    let lo = bins.length - 1,
      hi = 0;
    for (let k = 0; k < 3; k++) {
      v.copy(t[k]);
      const at = clamp(Math.floor(((v[axis] - box.min[axis]) / len) * bins.length), 0, bins.length - 1);
      bins[at].expandByPoint(v);
      lo = Math.min(lo, at);
      hi = Math.max(hi, at);
    }
    for (let k = lo + 1; k < hi; k++) bins[k].union(bins[lo]).union(bins[hi]);
  }
  const answer = [];
  let last = -1,
    group;
  for (const [j, b] of bins.entries()) {
    if (b.isEmpty()) continue;
    if (!group || ((j - last - 1) * len) / bins.length > 0.26) {
      group = new Box3();
      answer.push(group);
    }
    group.union(b);
    last = j;
  }
  return answer.length > 1 ? answer : [box];
}

function islands(mesh, box) {
  if (span(box) < 0.42) return [box];
  let boxes = [box];
  for (const axis of ['z', 'x', 'y']) {
    const next = [];
    for (const b of boxes) next.push(...splitAxis(mesh, b, axis));
    boxes = next;
  }
  return boxes;
}

function mergePieces(pieces, gap) {
  const list = [];
  for (const piece of pieces) {
    const group = { box: piece.box.clone(), meshes: new Set([piece.mesh]) };
    for (let i = list.length - 1; i >= 0; i--) {
      const other = list[i];
      if (!group.box.clone().expandByScalar(gap).intersectsBox(other.box)) continue;
      group.box.union(other.box);
      for (const m of other.meshes) group.meshes.add(m);
      list.splice(i, 1);
    }
    list.push(group);
  }
  return list;
}

export function changedMeshes(model, before, after) {
  const changed = [];
  if (!before) return changed;
  for (const [i, m] of model.meshes.entries()) {
    if (before.visible[i] !== after.visible[i]) {
      changed.push(i);
      continue;
    }
    if (!after.visible[i]) continue;
    const different = (k) => k && before.signals[m.part]?.[k] !== after.signals[m.part]?.[k];
    if (
      m.subs.some(
        (s) =>
          (s.blend && different(s.scale)) ||
          s.swaps.some(([k]) => different(k)) ||
          s.lights.some(([k]) => different(k)),
      )
    )
      changed.push(i);
  }
  return changed;
}

export class Locator {
  constructor(model, groups) {
    this.model = model;
    this.groups = groups;
    this.hull = new Box3(...model.bounds.map((a) => new V(...a)));
    const rawParts =
      model.bodyBoundsParts?.length ? model.bodyBoundsParts : [model.bodyBounds || model.bounds];
    this.bodyParts = rawParts.map((b) => new Box3(...b.map((a) => new V(...a))));
    this.body = this.bodyParts[0].clone();
    this.center = mid(this.body);
    this.bodySize = size(this.body);
    // Derive realistic interior eye height from OMSI driver/pax cameras (clamped inside real cabin roofline)
    const paxY = model.bus.pax?.[1];
    const drvY = model.bus.driver?.[1];
    const rawEye = paxY ?? drvY ?? this.body.min.y + this.bodySize.y * 0.58;
    this.eyeY = clamp(rawEye, this.body.min.y + 1.25, this.body.max.y - 0.36);
    this.cached = new WeakMap();
  }

  bodyAt(p) {
    if (this.bodyParts.length <= 1) return this.body;
    let best = this.bodyParts[0],
      bestD = Infinity;
    for (const b of this.bodyParts) {
      const d = b.distanceToPoint(p);
      if (d < bestD) {
        best = b;
        bestD = d;
      }
    }
    return best;
  }

  orientPlace(o, name, door, direction) {
    const p = o.p,
      extent = size(o.box),
      body = this.bodyAt(p),
      bCenter = mid(body),
      bSize = size(body),
      halfX = bSize.x * 0.5;
    const dzFront = p.z - body.min.z,
      dzRear = body.max.z - p.z,
      dz = Math.min(dzFront, dzRear);
    const roof = roofName.test(name);
    const top =
      !o.inside &&
      (roof ||
        (p.y > body.max.y - 0.38 &&
          extent.y < 0.78 &&
          Math.abs(p.x) < halfX * 0.92 &&
          dz > 0.75 &&
          !direction));
    const end =
      direction === 'front' ||
      direction === 'rear' ||
      (dz < 1.1 &&
        !door &&
        !top &&
        (!direction || /front|rear/.test(direction)) &&
        (Math.abs(p.x) < halfX * 0.88 || extent.z < extent.x));
    const sign = (v) => (v < 0 ? -1 : 1);
    const surf = o.deltaNormal?.lengthSq() > 0.2 ? o.deltaNormal : surfaceNormal(o.meshes, o.box);

    o.top = top;
    o.door = door;

    if (o.inside) {
      const cockpit = dzFront < 2.45;
      const origin =
        cockpit && this.model.bus.driver
          ? new V(...this.model.bus.driver)
          : new V(
              0,
              this.eyeY,
              clamp(p.z + (p.z < bCenter.z ? 1.05 : -1.05), body.min.z + 0.75, body.max.z - 0.75),
            );
      const toVantage = origin.clone().sub(p);
      if (toVantage.lengthSq() > 0.04) toVantage.normalize();
      else toVantage.set(0, 0.08, 1).normalize();
      if (surf && surf.dot(toVantage) > 0.25) {
        o.normal = surf.clone().multiplyScalar(0.5).addScaledVector(toVantage, 0.5).normalize();
      } else {
        o.normal = toVantage;
      }
      return;
    }

    if (top) {
      // Crisp 3/4 elevated side-top view (~40° elevation) shows 3D profile & roof layout cleanly
      // without shoving roof AC units into the top-left HUD corner.
      const sx = Math.abs(p.x) > 0.22 ? sign(p.x) : 1;
      const sz = p.z <= bCenter.z ? -0.34 : 0.34;
      o.normal = new V(sx * 0.74, 0.64, sz).normalize();
      return;
    }

    const high = p.y > body.min.y + bSize.y * 0.65;
    const ny = high ? 0.08 : 0.14;
    let geomDir;
    if (end) {
      const zSign = direction === 'front' ? -1 : direction === 'rear' ? 1 : dzFront <= dzRear ? -1 : 1;
      // A head-on view hides the depth of a swept-back brow. Show its
      // profile from the same front corner in the viewport and option cards.
      if (zSign < 0 && high && extent.x > bSize.x * 0.65 && extent.z > 0.25 && extent.y < 1) {
        o.profile = true;
        o.normal = new V(0.88, 0.12, -0.52).normalize();
        return;
      }
      const xLean = Math.abs(p.x) > 0.35 ? 0.24 * sign(p.x) : 0.14;
      geomDir = new V(xLean, ny, zSign).normalize();
    } else {
      const xSign = direction === 'left' ? -1 : direction === 'right' ? 1 : sign(p.x || 1);
      const zLean = door ? -0.22 : p.z < bCenter.z ? -0.18 : 0.14;
      geomDir = new V(xSign, ny, zLean).normalize();
    }
    const outward = p.clone().sub(bCenter).normalize();
    if (surf && surf.dot(outward) > 0.35 && surf.dot(geomDir) > 0.35) {
      o.normal = surf.clone().multiplyScalar(0.55).addScaledVector(geomDir, 0.45).normalize();
      o.normal.y = clamp(o.normal.y, 0.04, 0.36);
      o.normal.normalize();
    } else {
      o.normal = geomDir;
    }
  }

  locations(variable, state, before = null) {
    const name = variable.name,
      anchor = state.anchors[name],
      door = doorName.test(name),
      direction = name.match(boardPos)?.[1]?.toLowerCase();

    // Prefer exact geometric Delta clusters computed in Rust (unchanged copy-pasted geometry
    // like identical headlights and opposite-side switches are already stripped!).
    if (anchor?.spots?.length) {
      const list = [];
      for (const s of anchor.spots) {
        const box = new Box3(new V(...s.box[0]), new V(...s.box[1]));
        if (box.isEmpty()) continue;
        const p = new V(...s.p);
        // One switch may change both the cabin button and its outside counterpart.
        const exterior = s.ids?.length && s.ids.every(id =>
          /(?:^|[\\/])[^\\/]*_ext(?:_|\.)/i.test(this.model.meshes[id]?.file || ''));
        const inside = !!anchor.inside && !exterior;
        // For long interior cabin strips (seats, curtains, carpets, luggage racks), focus a
        // clean 1.9m front-mid showcase section instead of backing up behind cabin partitions.
        if (inside && seatName.test(name) && size(box).z > 2.6) {
          box.max.z = box.min.z + 1.9;
          if (box.min.x < -0.5 && box.max.x > 0.5) box.max.x = -0.15;
          box.max.y = Math.min(box.max.y, box.min.y + 1.45);
          p.copy(mid(box));
        }
        const meshes = new Set();
        for (const id of s.ids || []) {
          const g = this.groups[id];
          if (g) for (const m of g.children) meshes.add(m);
        }
        const dn = s.normal ? new V(...s.normal) : null;
        const o = { box, p, meshes, inside, area: s.area || 0, deltaNormal: dn };
        o.frontDisplay = variable.matrix && !direction && p.z < this.body.min.z + 1.05;
        this.orientPlace(o, name, door, direction);
        list.push(o);
      }
      if (list.length) return list;
    }

    // Fallback path when no Rust Delta spots exist (e.g. inactive variable inspected via "显示全部变量")
    const changed = changedMeshes(this.model, before, state);
    const visible = changed.filter((i) => state.visible[i]);
    let ids = visible.length ? visible : changed.length ? changed : anchor?.ids || [];
    if (door || variable.matrix) {
      const matching = ids.filter((i) =>
        door ? /door|tuer|tür/i.test(this.model.meshes[i].file) : this.model.meshes[i].display,
      );
      if (matching.length) ids = matching;
    }
    const roof = roofName.test(name);
    const pieces = [];
    for (const i of ids) {
      const g = this.groups[i],
        m = this.model.meshes[i];
      const screens = variable.matrix && m.display && m.subs.some((s) => s.script != null);
      for (const [j, mesh] of g.children.entries()) {
        if (screens && m.subs[j].script == null) continue;
        if (!this.cached.has(mesh)) this.cached.set(mesh, islands(mesh, mesh.geometry.boundingBox));
        for (const local of this.cached.get(mesh)) {
          const box = local.clone().applyMatrix4(g.matrixWorld);
          if (!box.isEmpty()) pieces.push({ mesh, box });
        }
      }
    }
    let list = mergePieces(pieces, door ? 1.45 : 0.28);
    const testSide = (p) =>
      direction === 'left'
        ? p.x < -0.72
        : direction === 'right'
          ? p.x > 0.72
          : direction === 'rear'
            ? p.z > this.hull.max.z - 1.3
            : direction === 'front'
              ? p.z < this.hull.min.z + 1.3
              : true;
    if (direction) list = list.filter((o) => testSide(mid(o.box)));
    if (roof && list.some((o) => mid(o.box).y > this.center.y + 0.55))
      list = list.filter((o) => mid(o.box).y > this.center.y + 0.55);
    if (door && list.length > 1) list = list.sort((a, b) => span(b.box) - span(a.box)).slice(0, 1);
    for (const o of list) {
      o.inside =
        anchor?.inside ??
        (Math.abs(mid(o.box).x) < 1.05 && mid(o.box).y < this.center.y + 0.78 && this.body.containsPoint(mid(o.box)));
      if (o.inside && seatName.test(name) && size(o.box).z > 2.6) {
        o.box.max.z = o.box.min.z + 1.9;
        if (o.box.min.x < -0.5 && o.box.max.x > 0.5) o.box.max.x = -0.15;
        o.box.max.y = Math.min(o.box.max.y, o.box.min.y + 1.45);
      }
      o.p = mid(o.box);
      o.area = span(o.box) * span(o.box);
      this.orientPlace(o, name, door, direction);
    }
    return list.sort((a, b) => a.p.z - b.p.z || b.p.x - a.p.x);
  }

  closest(list, eye, previous) {
    if (!list.length) return -1;
    if (previous) {
      return list.reduce(
        (best, o, i) => (o.p.distanceToSquared(previous) < list[best].p.distanceToSquared(previous) ? i : best),
        0,
      );
    }
    // A list selection compares fonts on the large front display. A click on a
    // side or rear pin uses the explicit position above.
    const display = list.findIndex((o) => o.frontDisplay);
    if (display >= 0) return display;
    // On initial selection, restrict to primary-significance spots (>= 35% of largest changed area)
    // so a small secondary spot never steals focus from the main geometry change.
    const maxArea = list.reduce((m, o) => Math.max(m, o.area || 0), 0);
    const thresh = maxArea * 0.35;
    const cost = (o) =>
      o.p.distanceTo(eye) + (o.inside ? 0 : 5 * (1 - o.normal.dot(eye.clone().sub(o.p).normalize())));
    let best = 0,
      bestCost = Infinity;
    for (let i = 0; i < list.length; i++) {
      const o = list[i];
      if (maxArea > 0 && (o.area || 0) < thresh) continue;
      const c = cost(o);
      if (c < bestCost) {
        best = i;
        bestCost = c;
      }
    }
    return best;
  }

  frame(place, aspect, angle = 0, probe = true, thumb = false) {
    const { p, normal, box, inside, door, top, meshes } = place;
    const extent = size(box);
    const boxOffset = mid(box).sub(p);
    const diag = extent.length();
    // Tighter FOV for small interior switches so they fill the view cleanly; telephoto 35° outside
    const fov = inside ? (diag < 0.45 ? 46 : 58) : 35;
    const fill = place.profile ? (thumb ? 0.83 : 0.71) : thumb ? (inside ? 0.66 : 0.68) : inside ? 0.56 : 0.54;
    const body = this.bodyAt(p),
      bSize = size(body);

    const targets = [];
    if (probe) {
      const samples = [];
      for (const m of meshes) samples.push(...sample(m, box));
      if (samples.length) {
        const axis = extent.y > Math.max(extent.x, extent.z) ? 'y' : extent.x > extent.z ? 'x' : 'z';
        samples.sort((a, b) => a[axis] - b[axis]);
        for (const q of [0.15, 0.38, 0.5, 0.64, 0.85])
          targets.push(samples[Math.floor(q * (samples.length - 1))]);
      }
    }
    if (!targets.length) targets.push(p);

    // Include opaque and alpha-cutout walls/frames as blockers (skip transparent glass)
    const blockers = [];
    if (probe)
      for (const g of this.groups)
        if (g.visible)
          for (const m of g.children)
            if (m.visible && !meshes.has(m) && !m.material.transparent)
              blockers.push({ m, b: m.geometry.boundingBox.clone().applyMatrix4(m.matrixWorld) });

    // Build prioritized candidate camera directions (multi-yaw + multi-pitch)
    const yawPitch = inside
      ? [
          [0, 0],
          [0.42, 0],
          [-0.42, 0],
          [0, 0.18],
          [0, -0.16],
          [0.88, 0.08],
          [-0.88, 0.08],
          [1.4, 0],
          [-1.4, 0],
          [Math.PI, 0.08],
        ]
      : top
        ? [
            [0, 0],
            [0.45, -0.06],
            [-0.45, -0.06],
            [0, 0.18],
            [0.95, 0],
            [-0.95, 0],
            [Math.PI, 0],
          ]
        : [
            [0, 0],
            [0.32, 0.06],
            [-0.32, 0.06],
            [0, 0.22],
            [0.64, 0.1],
            [-0.64, 0.1],
            [0, -0.1],
            [1.0, 0.14],
            [-1.0, 0.14],
          ];

    const halfW = Math.min(0.94, Math.max(0.55, bSize.x * 0.38));
    const minInY = Math.max(body.min.y + 0.72, this.eyeY - 0.85);
    const maxInY = body.max.y - 0.24;
    const minInZ = body.min.z + 0.44;
    const maxInZ = body.max.z - 0.48;
    const bodyPad = body.clone().expandByScalar(0.45);
    const bodyInner = body.clone().expandByScalar(0.15);

    const candidatePositions = [];
    for (const [index, [yaw, pitch]] of yawPitch.entries()) {
      const dir = normal.clone().applyAxisAngle(up, yaw + angle);
      if (angle && top) dir.y = clamp(dir.y, 0.45, 0.78);
      else if (angle && Math.abs(dir.y) > 0.82) dir.setY(0.38).normalize();
      const sideAxis = up.clone().cross(dir);
      if (sideAxis.lengthSq() > 1e-4 && pitch !== 0) {
        dir.applyAxisAngle(sideAxis.normalize(), pitch).normalize();
      }
      const right = up.clone().cross(dir);
      if (right.lengthSq() < 1e-4) right.set(1, 0, 0);
      else right.normalize();
      const vertical = dir.clone().cross(right).normalize();
      const tangent = Math.tan(degToRad(fov * 0.5));
      let d = 0;
      for (const x of [-0.5, 0.5])
        for (const y of [-0.5, 0.5])
          for (const z of [-0.5, 0.5]) {
            // The area-weighted target may be offset from the box centre.
            const c = new V(x, y, z).multiply(extent).add(boxOffset);
            const width = Math.abs(c.dot(right)) / Math.max(0.1, aspect),
              height = Math.abs(c.dot(vertical));
            d = Math.max(d, c.dot(dir) + Math.max(width, height) / (tangent * fill));
          }
      const minD = inside ? (diag < 0.25 ? 0.28 : 0.38) : door ? 3.6 : thumb ? 1.15 : 1.35;
      const maxD = inside ? 2.4 : 11.5;
      d = clamp(d + 0.08, minD, maxD);
      const pos = p.clone().addScaledVector(dir, d);
      if (inside) {
        pos.x = clamp(pos.x, -halfW, halfW);
        pos.z = clamp(pos.z, minInZ, maxInZ);
        pos.y = clamp(pos.y, minInY, maxInY);
      } else {
        // Strictly keep exterior camera outside the bus body hull so it never clips inside
        if (bodyPad.containsPoint(pos)) {
          // Exit through the first hull plane along the ray, including offset trailers.
          const exit = (axis) => {
            const v = dir[axis];
            if (Math.abs(v) < 1e-6) return Infinity;
            return ((v > 0 ? bodyPad.max : bodyPad.min)[axis] - p[axis]) / v;
          };
          const push = Math.min(exit('x'), dir.y > 0 ? exit('y') : Infinity, exit('z')) + 0.1;
          pos.copy(p).addScaledVector(dir, clamp(push, d, maxD));
        }
        pos.y = Math.max(pos.y, body.min.y + 0.28);
      }
      // When user explicitly clicked "换角度", strongly prefer index 0 (the requested angle)
      const anglePenalty = angle ? index * 0.45 : index * 0.14;
      candidatePositions.push({ pos, d, penalty: anglePenalty });
    }

    // Add real cabin anchor viewpoints for interior targets (driver seat & aisle front/back)
    if (inside && !angle) {
      if (p.z < body.min.z + 2.6 && this.model.bus.driver) {
        const drv = new V(...this.model.bus.driver);
        drv.y = clamp(drv.y, minInY, maxInY);
        candidatePositions.push({ pos: drv, d: Math.max(0.45, drv.distanceTo(p)), penalty: 0.12 });
      }
      for (const dz of [1.0, -1.0, 1.7, -1.7]) {
        const aisle = new V(0, clamp(this.eyeY, minInY, maxInY), clamp(p.z + dz, minInZ, maxInZ));
        candidatePositions.push({ pos: aisle, d: Math.max(0.45, aisle.distanceTo(p)), penalty: 0.35 });
      }
    }

    let best = null,
      score = -Infinity;
    let pullFallback = null,
      bestGap = -1;

    for (const { pos, d, penalty } of candidatePositions) {
      const len = pos.distanceTo(p);
      if (len < 0.14) continue;
      let clear = 0;
      let nearClip = false;
      let deepestHitDist = -1;
      if (probe) {
        // Near-lens clearance check: ensure no seatback/pillar/ceiling grazes right in front of lens
        const fwd = p.clone().sub(pos).normalize();
        const nearRay = new Raycaster(pos, fwd, 0.01, Math.min(0.22, len * 0.45));
        for (const { m, b } of blockers) {
          if (!nearRay.ray.intersectsBox(b)) continue;
          if (nearRay.intersectObject(m, false).length) {
            nearClip = true;
            break;
          }
        }
        for (const [ti, v] of targets.entries()) {
          const delta = v.clone().sub(pos),
            distance = delta.length();
          if (distance < 0.08) {
            clear++;
            continue;
          }
          const ray = new Raycaster(pos, delta.normalize(), 0.025, distance - 0.025);
          let blocked = false;
          for (const { m, b } of blockers) {
            if (!ray.ray.intersectsBox(b)) continue;
            const hits = ray.intersectObject(m, false);
            if (hits.length) {
              blocked = true;
              if (ti === 0) deepestHitDist = Math.max(deepestHitDist, hits[hits.length - 1].distance);
              break;
            }
          }
          if (!blocked) clear++;
        }
      } else {
        clear = targets.length;
      }

      if (deepestHitDist > 0) {
        const remaining = len - deepestHitDist;
        const dirToTarget = p.clone().sub(pos).normalize();
        const pulled = pos.clone().addScaledVector(dirToTarget, deepestHitDist + (inside ? 0.12 : 0.24));
        // Never allow exterior pullFallback to push the camera INSIDE the bus body!
        const safeOutside = inside || !bodyInner.containsPoint(pulled);
        if (safeOutside && remaining > bestGap && remaining >= (inside ? 0.28 : 0.7)) {
          bestGap = remaining;
          pullFallback = pulled;
        }
      }

      // Cabin clamps and aisle viewpoints change the actual framing. Penalise
      // candidates that crop the part even if the centre ray is unobstructed.
      const forward = p.clone().sub(pos).normalize();
      const horizontal = forward.clone().cross(up).normalize();
      const vertical = horizontal.clone().cross(forward);
      const slope = Math.tan(degToRad(fov * 0.5));
      let crop = 0;
      for (const x of [box.min.x, box.max.x])
        for (const y of [box.min.y, box.max.y])
          for (const z of [box.min.z, box.max.z]) {
            const delta = new V(x, y, z).sub(pos);
            const height = Math.max(0.01, delta.dot(forward) * slope);
            crop = Math.max(crop, Math.abs(delta.dot(horizontal)) / (height * aspect) - 0.9,
              Math.abs(delta.dot(vertical)) / height - 0.9);
          }
      const ratioPenalty = Math.max(0, 1 - len / d) * 1.4;
      const clipPenalty = nearClip ? 4.5 : 0;
      const quality = (clear / targets.length) * 10 - penalty - ratioPenalty - clipPenalty - Math.min(5, crop * 4);
      if (quality > score) {
        best = { pos, target: p.clone(), fov, clear };
        score = quality;
      }
      if (!probe || (clear === targets.length && !crop && !nearClip && len > d * 0.84)) break;
    }

    if (probe && best && best.clear === 0 && pullFallback) {
      return { pos: pullFallback, target: p.clone(), fov };
    }
    return best
      ? { pos: best.pos, target: best.target, fov: best.fov }
      : { pos: p.clone().addScaledVector(normal, inside ? 0.65 : 1.8), target: p.clone(), fov };
  }
}
