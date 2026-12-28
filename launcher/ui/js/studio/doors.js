import { Euler, MathUtils, Matrix4, Vector3 } from './vendor/three.module.min.js';

const rad = MathUtils.degToRad;
export function drive(points, x) {
  if (!points.length) return x;
  if (x <= points[0][0]) return points[0][1];
  for (let i = 1; i < points.length; i++) {
    const [a, b] = points[i - 1],
      [d, e] = points[i];
    if (x <= d && d > a) return MathUtils.lerp(b, e, (x - a) / (d - a));
  }
  return points.at(-1)[1];
}

function motion(model, a, x) {
  const [rx, ry, rz] = a.angles.map(rad);
  // OMSI's origin describes a change of basis. Convert from Z-up after
  // applying the inverse origin rotation. A translation is a polar vector.
  const axis = a.local
    ? new Vector3(...model.axis)
    : new Vector3(1, 0, 0).applyEuler(new Euler(-rx, -rz, ry, 'YZX'));
  const amount = drive(a.curve, x) * a.amount;
  if (!amount || axis.lengthSq() < 1e-12) return new Matrix4();
  axis.normalize();
  if (!a.rotate) return new Matrix4().makeTranslation(axis.multiplyScalar(amount));
  // An axial vector also changes sign across the handedness conversion.
  // A negative-determinant local frame cancels that reflection.
  const sign = a.local && model.mirrored ? 1 : -1;
  const pivot = new Vector3(...(a.local ? model.pivot : a.pivot));
  return new Matrix4()
    .makeTranslation(pivot)
    .multiply(new Matrix4().makeRotationAxis(axis, rad(sign * amount)))
    .multiply(new Matrix4().makeTranslation(pivot.negate()));
}

// Compose the local operations in file order, then the animation parent and
// finally the trailer offset. All O3D vertices are already in part coordinates.
export function pose(meshes, groups, visible, x) {
  const table = new Map(),
    done = new Map(),
    path = new Set();
  const key = (m, id) => m.part + '|' + id;
  for (const [i, m] of meshes.entries()) {
    if (m.id && (visible[i] || !table.has(key(m, m.id)))) table.set(key(m, m.id), m);
  }
  function transform(m) {
    if (done.has(m)) return done.get(m);
    if (path.has(m)) return new Matrix4();
    path.add(m);
    const parent = m.parent && table.get(key(m, m.parent));
    const result = new Matrix4();
    if (x) for (const a of m.motion) result.premultiply(motion(m, a, x));
    if (parent) result.premultiply(transform(parent));
    path.delete(m);
    done.set(m, result);
    return result;
  }
  for (const [i, m] of meshes.entries()) {
    const g = groups[i];
    g.matrix.makeTranslation(...m.offset);
    if (x && (m.parent || m.motion.length)) g.matrix.multiply(transform(m));
    g.matrixWorldNeedsUpdate = true;
  }
}
