// Builds the props pack (what people carry) from the Sketchfab models in models.json:
//   SKETCHFAB_TOKEN=... node build.mjs <work dir>
// writes <work dir>/props/<piece>.glb, props.json and CREDITS.txt, ready to zip.
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { getBounds, flatten, join, weld, simplify, dedup, prune, textureCompress, transformMesh } from '@gltf-transform/functions';
import { MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';
import { mat4 } from 'gl-matrix';
import fs from 'fs';
import path from 'path';

const MODELS = JSON.parse(fs.readFileSync(new URL('./models.json', import.meta.url)));
const work = process.argv[2];
if (!work) throw new Error('usage: node build.mjs <work dir>');
const raw = path.join(work, 'raw');
const out = path.join(work, 'props');
fs.mkdirSync(raw, { recursive: true });
fs.mkdirSync(out, { recursive: true });
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS);
await MeshoptSimplifier.ready;

async function download(piece, m) {
  const file = path.join(raw, `${piece}.glb`);
  if (fs.existsSync(file)) return file;
  // A model with a direct `url` (a GLB anyone may download, e.g. a CC0 release asset)
  // needs no account; Sketchfab models go through the API with the token below.
  if (m.url) {
    const r = await fetch(m.url);
    if (!r.ok) throw new Error(`${piece}: download ${r.status} from ${m.url}`);
    fs.writeFileSync(file, Buffer.from(await r.arrayBuffer()));
    return file;
  }
  const uid = m.uid;
  const token = process.env.SKETCHFAB_TOKEN;
  if (!token) throw new Error('SKETCHFAB_TOKEN is needed to download the models');
  const r = await fetch(`https://api.sketchfab.com/v3/models/${uid}/download`, { headers: { Authorization: `Token ${token}` } });
  if (!r.ok) throw new Error(`${piece}: Sketchfab download ${r.status}`);
  const url = (await r.json()).glb?.url;
  if (!url) throw new Error(`${piece}: no glb download`);
  fs.writeFileSync(file, Buffer.from(await (await fetch(url)).arrayBuffer()));
  return file;
}

const tris = root => root.listMeshes().flatMap(m => m.listPrimitives()).reduce((t, p) => t + (p.getIndices()?.getCount() ?? 0) / 3, 0);
const verts = doc => doc.getRoot().listMeshes().flatMap(m => m.listPrimitives()).flatMap(p => {
  const a = p.getAttribute('POSITION');
  return Array.from({ length: a.getCount() }, (_, i) => a.getElement(i, []));
});
const apply = (doc, m) => doc.getRoot().listMeshes().forEach(mesh => transformMesh(mesh, m));
const hex = h => [0, 2, 4].map(i => +Math.pow(parseInt(h.slice(i, i + 2), 16) / 255, 2.2).toFixed(4));

// The game reads glTF (x, y up, z) as (x, -z forward, y up): a piece faces glTF -z.
function fit(doc, f) {
  let m = mat4.create();
  mat4.rotateY(m, m, f.yaw * Math.PI / 180);
  apply(doc, m);
  let v = verts(doc);
  const lo = [0, 1, 2].map(i => Math.min(...v.map(p => p[i])));
  const hi = [0, 1, 2].map(i => Math.max(...v.map(p => p[i])));
  const s = f.height / (hi[1] - lo[1]);
  m = mat4.create();
  mat4.scale(m, m, [s, s, s]);
  mat4.translate(m, m, [0, -lo[1], 0]);
  apply(doc, m);
  v = verts(doc);
  const H = Math.max(...v.map(p => p[1]));
  const mid = i => (Math.min(...v.map(p => p[i])) + Math.max(...v.map(p => p[i]))) / 2;
  const mean = sel => { const q = v.filter(sel); return [0, 1, 2].map(i => q.reduce((a, p) => a + p[i], 0) / q.length); };
  const t = {
    top: () => [-mid(0), -H, -mid(2)],
    cane: () => { const tip = mean(p => p[1] < 0.05); return [-tip[0], -H, -tip[2]]; },
    back: () => [-mid(0), -(H - 0.15), -Math.min(...v.map(p => p[2]))],
    handle: () => [-mid(0), 0, -mean(p => p[1] > H - 0.05)[2]],
    grips: () => [-mid(0), 0, -mean(p => p[1] > H - 0.06)[2]],
    seat: () => [-mid(0), 0, -mid(2)],
  }[f.anchor]();
  m = mat4.create();
  mat4.translate(m, m, t);
  apply(doc, m);
}

// A recolourable material's texture turns to a light grey that each colour tints.
async function level(material) {
  material.setBaseColorFactor([1, 1, 1, 1]);
  const tex = material.getBaseColorTexture();
  if (!tex) return;
  const img = sharp(Buffer.from(tex.getImage())).greyscale();
  const { data } = await img.clone().raw().toBuffer({ resolveWithObject: true });
  const sorted = Uint8Array.from(data).sort();
  const hi = Math.max(sorted[Math.floor(sorted.length * 0.95)], 1);
  tex.setImage(new Uint8Array(await img.linear(235 / hi, 0).jpeg({ quality: 85 }).toBuffer())).setMimeType('image/jpeg');
}

const palettes = {};
const credits = ['What people carry in openOMSI: models from Sketchfab, reduced, rescaled and retextured.', ''];
for (const [piece, m] of Object.entries(MODELS)) {
  const doc = await io.read(await download(piece, m));
  const root = doc.getRoot();
  for (const mat of root.listMaterials()) {
    mat.setMetallicRoughnessTexture(null).setOcclusionTexture(null).setEmissiveTexture(null);
  }
  await doc.transform(flatten(), dedup(), join(), weld());
  const before = tris(root);
  await doc.transform(simplify({ simplifier: MeshoptSimplifier, ratio: Math.min(1, m.triangles / before), error: 0.04 }));
  for (const node of root.listNodes()) {
    if (node.getMesh()) transformMesh(node.getMesh(), node.getWorldMatrix());
  }
  for (const node of root.listNodes()) node.setTranslation([0, 0, 0]).setRotation([0, 0, 0, 1]).setScale([1, 1, 1]);
  const b = getBounds(root.listScenes()[0]);
  const c = mat4.create();
  mat4.translate(c, c, [-(b.min[0] + b.max[0]) / 2, -b.min[1], -(b.min[2] + b.max[2]) / 2]);
  apply(doc, c);
  await doc.transform(
    textureCompress({ encoder: sharp, targetFormat: 'jpeg', resize: [512, 512], quality: 85 }),
    textureCompress({ encoder: sharp, targetFormat: 'png', resize: [512, 512] }),
    prune(), dedup(),
  );
  fit(doc, m);
  if (m.base) root.listMaterials().forEach(mat => mat.setBaseColorFactor([...hex(m.base), 1]));
  if (m.tint) {
    const mats = root.listMaterials();
    for (const k of m.tint) await level(mats[k]);
    palettes[piece] = { tint: m.tint, colours: m.colours.map(hex) };
  }
  await io.write(path.join(out, `${piece}.glb`), doc);
  console.log(piece.padEnd(12), 'triangles', before, '->', tris(root));
  const source = m.source ?? `https://sketchfab.com/3d-models/${m.uid}`;
  const licence = m.licence ?? 'CC BY 4.0 (https://creativecommons.org/licenses/by/4.0/)';
  credits.push(`${piece}.glb: "${m.title}" by ${m.author}, ${source}, licensed ${licence}; changed: fewer triangles, rescaled, moved, textures resized${m.tint ? ' and greyed for tinting' : ''}.`);
}
const packBytes = fs.readdirSync(out).reduce((n, f) => n + fs.statSync(path.join(out, f)).size, 0);
console.log('pack', (packBytes / 1048576).toFixed(2), 'MiB in', out);
fs.writeFileSync(path.join(out, 'props.json'), JSON.stringify(palettes, null, 1));
fs.writeFileSync(path.join(out, 'CREDITS.txt'), credits.join('\n') + '\n');
