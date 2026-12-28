import * as T from './vendor/three.module.min.js';
import { OrbitControls } from './vendor/OrbitControls.js';
import { pose } from './doors.js';
import { Locator, indexBounds } from './focus.js';
const V = T.Vector3,
  vec = (p) => new V(...p),
  rad = T.MathUtils.degToRad;
export function createStage(host, pins, url, stop) {
  let raf;
  const events = new AbortController();
  const listen = (event, fn) => window.addEventListener(event, fn, { signal: events.signal });
  const renderer = new T.WebGLRenderer({ antialias: true, powerPreference: 'high-performance' });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 1.6));
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.0;
  host.append(renderer.domElement);
  const scene = new T.Scene(),
    camera = new T.PerspectiveCamera(32, 1, 0.035, 200);
  camera.rotation.order = 'YXZ';
  const orbit = new OrbitControls(camera, renderer.domElement);
  orbit.enableDamping = true;
  orbit.dampingFactor = 0.11;
  orbit.maxDistance = 60;
  let fpYaw = 0,
    fpPitch = 0,
    dragMode = 0,
    dragId = -1,
    dragX = 0,
    dragY = 0;
  const keys = new Set();
  const moveCodes = new Set([
    'KeyW',
    'KeyA',
    'KeyS',
    'KeyD',
    'ArrowUp',
    'ArrowDown',
    'ArrowLeft',
    'ArrowRight',
    'KeyQ',
    'KeyE',
    'ShiftLeft',
    'ShiftRight',
  ]);
  const root = new T.Group(),
    rig = new T.Group(),
    platform = new T.Group();
  scene.add(root, rig, platform);
  let locator,
    model,
    groups = [],
    surfaces = [],
    points = [],
    cache = new Map(),
    signals = [],
    visible = [];
  let dirty = true,
    glide = null,
    open = 0,
    progress = 0,
    inside = false,
    mode = 0,
    dark = false,
    paint = 0,
    screen = 0;
  let center = new V(),
    length = 12,
    height = 3,
    route = '613',
    dest = 'GRUNDORF';
  let eyeLights = [],
    lampMap,
    spots = [];
  const clamp = T.MathUtils.clamp;
  const setDirty = () => {
    dirty = true;
  };
  orbit.addEventListener('change', setDirty);
  orbit.addEventListener('start', () => {
    glide = null;
    spin(false);
    stop();
  });
  function syncFpFromCamera() {
    const e = new T.Euler().setFromQuaternion(camera.quaternion, 'YXZ');
    fpYaw = e.y;
    fpPitch = clamp(e.x, rad(-82), rad(82));
  }
  function applyFpOrientation() {
    fpPitch = clamp(fpPitch, rad(-82), rad(82));
    camera.rotation.set(fpPitch, fpYaw, 0, 'YXZ');
    const fwd = new V(0, 0, -1).applyQuaternion(camera.quaternion);
    orbit.target.copy(camera.position).addScaledVector(fwd, 1.5);
    dirty = true;
  }
  function clampInsideCabin(pos) {
    if (!model) return;
    const [blo, bhi] = model.bodyBounds || model.bounds;
    const [, hi] = model.bounds;
    pos.x = clamp(pos.x, blo[0] + 0.16, bhi[0] - 0.16);
    pos.y = clamp(pos.y, blo[1] + 0.45, bhi[1] - 0.18);
    pos.z = clamp(pos.z, blo[2] + 0.22, Math.max(bhi[2], hi[2]) - 0.22);
  }
  const dom = renderer.domElement;
  dom.addEventListener('contextmenu', (e) => e.preventDefault());
  dom.addEventListener('pointerdown', (e) => {
    if (!inside || !model || (e.button !== 0 && e.button !== 2)) return;
    glide = null;
    spin(false);
    stop();
    dragMode = e.button === 0 ? 1 : 2;
    dragId = e.pointerId;
    dragX = e.clientX;
    dragY = e.clientY;
    dom.setPointerCapture?.(e.pointerId);
    e.preventDefault();
  });
  dom.addEventListener('pointermove', (e) => {
    if (!inside || !dragMode || e.pointerId !== dragId) return;
    const dx = e.clientX - dragX,
      dy = e.clientY - dragY;
    dragX = e.clientX;
    dragY = e.clientY;
    if (dragMode === 1) {
      // Rotate around the camera's own position (first-person look)
      const sens = 0.0036 * (camera.fov / 60);
      fpYaw -= dx * sens;
      fpPitch -= dy * sens;
      applyFpOrientation();
    } else if (dragMode === 2) {
      // Right-drag gently shifts camera laterally / vertically inside the cabin
      const scale = 0.0032;
      const right = new V(1, 0, 0).applyQuaternion(camera.quaternion);
      const upVec = new V(0, 1, 0);
      camera.position.addScaledVector(right, -dx * scale).addScaledVector(upVec, dy * scale);
      clampInsideCabin(camera.position);
      applyFpOrientation();
    }
  });
  function endDrag(e) {
    if (e.pointerId === dragId) {
      dragMode = 0;
      dragId = -1;
    }
  }
  dom.addEventListener('pointerup', endDrag);
  dom.addEventListener('pointercancel', endDrag);
  dom.addEventListener(
    'wheel',
    (e) => {
      if (!inside || !model) return;
      e.preventDefault();
      glide = null;
      const delta = Math.sign(e.deltaY) * Math.min(Math.abs(e.deltaY) * 0.04, 4.5);
      camera.fov = clamp(camera.fov + delta, 24, 82);
      camera.updateProjectionMatrix();
      dirty = true;
    },
    { passive: false },
  );
  function typingTarget(el) {
    if (!el) return false;
    const tag = el.tagName;
    return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || el.isContentEditable;
  }
  listen('keydown', (e) => {
    if (!inside || !model || e.ctrlKey || e.altKey || e.metaKey) return;
    if (typingTarget(document.activeElement)) return;
    if (!moveCodes.has(e.code)) return;
    keys.add(e.code);
    glide = null;
    if (e.code.startsWith('Arrow')) e.preventDefault();
  });
  listen('keyup', (e) => keys.delete(e.code));
  listen('blur', () => {
    keys.clear();
    dragMode = 0;
    dragId = -1;
  });
  function resize() {
    const w = host.clientWidth,
      h = host.clientHeight;
    if (!w || !h) return;
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
    renderer.setSize(w, h);
    dirty = true;
  }
  const observer = new ResizeObserver(resize);
  observer.observe(host);
  resize();
  function lightRig() {
    rig.clear();
    // Balanced bright 360-degree lighting: keeps white liveries & silver hubcaps detailed
    // without blowing out highlights while keeping the interior ceiling evenly illuminated.
    rig.add(new T.AmbientLight(0xffffff, 1.48), new T.HemisphereLight(0xffffff, 0xe8edf5, 0.82));
    for (const [x, y, z, a] of [
      [14, 18, -16, 0.44],
      [-14, 16, 16, 0.38],
      [14, 10, 14, 0.3],
      [-14, 10, -14, 0.3],
      [0, -14, -6, 0.48],
      [0, -14, 6, 0.48],
    ]) {
      const l = new T.DirectionalLight(0xffffff, a);
      l.position.set(x, y, z);
      rig.add(l);
    }
    eyeLights = [];
    const n = Math.max(3, Math.round(length / 4));
    for (let i = 0; i < n; i++) {
      const l = new T.PointLight(0xffffff, 3, 10, 1);
      l.position.set(0, model.bounds[0][1] + height * 0.52, center.z + length * ((i + 0.5) / n - 0.5));
      rig.add(l);
      eyeLights.push(l);
    }
    for (const l of rig.children) l.userData.day = l.intensity;
    // The floor shader provides a contact shadow and a circular recessed turntable.
    const floor = new T.Mesh(
      new T.PlaneGeometry(160, 160),
      new T.ShaderMaterial({
        uniforms: { halfLen: { value: length * 0.5 }, night: { value: dark ? 1 : 0 } },
        vertexShader:
          'varying vec2 xy; void main(){xy=position.xy;gl_Position=projectionMatrix*modelViewMatrix*vec4(position,1.);}',
        fragmentShader: `varying vec2 xy; uniform float halfLen; uniform float night;
   void main(){
     float r=length(xy),rad=halfLen+1.12;
     float edge=smoothstep(rad-.012,rad+.012,r);
     float rim=1.-smoothstep(.016,.033,abs(r-rad+.17));
     float gap=1.-smoothstep(.018,.042,abs(r-rad));
     vec2 q=abs(xy)-vec2(1.03,halfLen-.45);
     float d=length(max(vec2(0.),q))+min(max(q.x,q.y),0.);
     float occ=mix(.18,1.,smoothstep(-.34,.97,d));
     float lit=1.-smoothstep(rad*.4,rad*3.2,r);
     vec3 c=mix(vec3(.119,.136,.155),vec3(.238,.261,.287)-edge*.052,lit);
     c=(c+rim*.19-gap*.092)*occ;
     gl_FragColor=vec4(c*mix(1.,.46,night),1.);
   }`,
      }),
    );
    floor.position.set(0, model.bounds[0][1] - 0.015, center.z);
    floor.rotation.x = -Math.PI / 2;
    platform.add(floor);
  }
  function illumination() {
    scene.background = new T.Color(dark ? 0x0e1012 : 0x1e2328);
    for (const l of rig.children)
      l.intensity = l.userData.day * (dark ? (eyeLights.includes(l) && mode ? 0.86 : 0.165) : 1);
    if (platform.children.length) platform.children[0].material.uniforms.night.value = dark ? 1 : 0;
    for (const { sprite, info } of spots) {
      sprite.visible = mode > 0 && on(info.key, info.part);
      sprite.material.opacity = dark ? 0.94 : 0.63;
    }
    dirty = true;
  }
  function night(v) {
    dark = v;
    illumination();
    refresh();
  }
  function on(k, part, values = signals) {
    if (/fern|brake|brem|blinker|rueckfahr|reverse|warn|nebel|fog/.test(k)) return false;
    if (/abbl|fahrlicht|headlight|lowbeam/.test(k)) return mode === 2;
    if (
      /stand|beleuchtung|innenlicht|elec_busbar|licht_an|marker|parking|begrenz|light_main|schluss|tail|tagfahr/.test(
        k,
      ) ||
      !k
    )
      return mode > 0;
    return values[part]?.[k] > 0;
  }
  function glowTexture() {
    const c = document.createElement('canvas');
    c.width = c.height = 64;
    const ctx = c.getContext('2d'),
      g = ctx.createRadialGradient(32, 32, 0, 32, 32, 32);
    for (const [s, a] of [
      [0, 1],
      [0.18, 0.8],
      [0.37, 0.22],
      [1, 0],
    ])
      g.addColorStop(s, 'rgba(255,255,255,' + a + ')');
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, 64, 64);
    return new T.CanvasTexture(c);
  }
  function createLamps() {
    lampMap ??= glowTexture();
    for (const info of model.lights) {
      const mat = new T.SpriteMaterial({
        color: new T.Color(...info.color.map((n) => n / 255)),
        map: lampMap,
        transparent: true,
        depthWrite: false,
        blending: T.AdditiveBlending,
      });
      const sprite = new T.Sprite(mat);
      sprite.position.copy(vec(info.p)).addScaledVector(vec(info.dir), 0.038);
      sprite.scale.setScalar(clamp(info.size * 4, 0.16, 0.62));
      sprite.renderOrder = 5;
      root.add(sprite);
      spots.push({ sprite, info });
    }
  }
  function clear() {
    for (const entry of cache.values()) entry.dispose();
    root.traverse((o) => {
      if (o.isMesh) o.geometry.dispose();
      o.material?.dispose();
    });
    platform.children.forEach((o) => {
      o.geometry.dispose();
      o.material.dispose();
    });
    platform.clear();
    root.clear();
    cache.clear();
    rig.clear();
    pins.replaceChildren();
    groups = [];
    surfaces = [];
    spots = [];
    points = [];
    locator = null;
    mainFrame = null;
    pendingTextures = null;
    visible = [];
    model = null;
    open = progress = 0;
    screen = 0;
    glide = null;
    keys.clear();
    dragMode = 0;
    dragId = -1;
    spin(false);
    dirty = true;
  }
  function fittedText(uv) {
    const c = document.createElement('canvas');
    c.width = 1024;
    c.height = 512;
    const ctx = c.getContext('2d'),
      [a, b, d, e] = uv,
      w = clamp(b - a, 0.04, 1) * 1024,
      h = clamp(e - d, 0.04, 1) * 512;
    const x = Math.min((a - Math.floor(a)) * 1024, 1024 - w),
      y = Math.min((Math.ceil(e) - e) * 512, 512 - h);
    ctx.fillStyle = '#ffb449';
    ctx.font = 'bold ' + Math.max(6, h * 0.8) + 'px monospace';
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(w / h > 2.2 ? route + ' ' + dest : route, x + w / 2, y + h / 2, w * 0.94);
    return c;
  }
  function texture(id, slot, script = false, ctc = false, preview = 0) {
    if (id == null) return null;
    const idx = ctc || script ? paint : 0,
      rev = preview ? 'thumb' + preview : script ? screen : 0;
    const key = [id, idx, rev, slot.s.clamp, script ? slot.s.uv : ''].join('/');
    if (cache.has(key)) return cache.get(key);
    const t = new T.Texture();
    t.wrapS = t.wrapT = slot.s.clamp ? T.ClampToEdgeWrapping : T.RepeatWrapping;
    t.colorSpace = T.SRGBColorSpace;
    t.anisotropy = 4;
    const image = new Image();
    let done;
    t.userData.ready = new Promise((resolve) => (done = resolve));
    image.crossOrigin = 'anonymous';
    image.onload = () => {
      done();
      if (cache.get(key) !== t) return;
      t.image = image;
      t.needsUpdate = true;
      dirty = true;
    };
    image.onerror = () => {
      done();
      if (cache.get(key) !== t) return;
      if (script && slot.m.display) {
        t.image = fittedText(slot.s.uv);
      } else {
        const c = document.createElement('canvas');
        c.width = c.height = 1;
        const ctx = c.getContext('2d');
        ctx.fillStyle = script ? 'transparent' : 'white';
        ctx.fillRect(0, 0, 1, 1);
        t.image = c;
      }
      t.needsUpdate = true;
      dirty = true;
    };
    image.src =
      url + model.id + (preview ? '/sample/' : '/tex/') + id + '/' + idx + '?v=' + rev;
    cache.set(key, t);
    return t;
  }
  function build(meta, data) {
    model = meta;
    const [lo, hi] = meta.bounds;
    center = vec(lo).lerp(vec(hi), 0.5);
    height = hi[1] - lo[1];
    length = hi[2] - lo[2];
    for (const [i, m] of model.meshes.entries()) {
      const grp = new T.Group();
      grp.matrixAutoUpdate = false;
      grp.visible = false;
      groups.push(grp);
      root.add(grp);
      const buf = new T.InterleavedBuffer(new Float32Array(data, m.vo, m.vn * 8), 8);
      for (const s of m.subs) {
        const geo = new T.BufferGeometry();
        for (const [k, n, offset] of [
          ['position', 3, 0],
          ['normal', 3, 3],
          ['uv', 2, 6],
        ])
          geo.setAttribute(k, new T.InterleavedBufferAttribute(buf, n, offset));
        geo.setIndex(new T.BufferAttribute(new Uint32Array(data, s.io, s.n), 1));
        indexBounds(geo);
        const st = s.script != null,
          [r, g, b, a] = s.color;
        const mat = new T.MeshStandardMaterial({
          color: st ? 0xffffff : new T.Color(r, g, b),
          opacity: st ? 1 : clamp(a, 0.05, 1),
          transparent: s.blend,
          depthWrite: !s.blend,
          alphaTest: st ? 0.08 : s.cut ? 0.35 : 0,
          roughness: st ? 0.4 : 0.78,
          metalness: 0,
          // Interior back faces (notably wheel wells) must not cover the tyres.
          side: s.twoSided || st || s.blend ? T.DoubleSide : T.FrontSide,
          // Clamped text overlays can share the exact surface of the plate beneath.
          polygonOffset: st || (s.clamp && s.blend),
          polygonOffsetFactor: -1,
          polygonOffsetUnits: s.clamp && s.blend ? -2 : 0,
        });
        const mesh = new T.Mesh(geo, mat);
        mesh.renderOrder = st ? 3 : s.blend ? 2 : 0;
        grp.add(mesh);
        surfaces.push({ m, s, mat, mesh, i, st });
      }
    }
    locator = new Locator(model, groups);
    lightRig();
    createLamps();
    illumination();
    doorMatrices(0);
    view(0, true);
  }
  function collect(state, interior, preview = 0) {
    const active = new Set(),
      slots = [];
    for (const slot of surfaces) {
      const { m, s, st, i } = slot;
      if (!state.visible[i] || (interior ? m.vp === 1 : m.vp === 2)) continue;
      const scale = s.blend ? state.signals[m.part]?.[s.scale] : null;
      if (st ? !screen && !preview : scale != null && scale <= 0.005) continue;
      const enabled = ([k]) => on(k, m.part, state.signals);
      const swap = s.swaps.find(enabled),
        light = s.lights.find(enabled);
      const map = texture(swap?.[1] ?? s.tex, slot, st, s.ctc, st && m.display ? preview : 0);
      const glow = st ? map : light ? texture(light[1], slot) : null;
      if (map) active.add(map);
      if (glow) active.add(glow);
      slots.push({ slot, map, glow, scale });
    }
    return { state, interior, slots, active };
  }
  function bindFrame(frame) {
    const { state, interior, slots } = frame;
    for (const [i, g] of groups.entries()) {
      const vp = model.meshes[i].vp;
      g.visible = !!state.visible[i] && (interior ? vp !== 1 : vp !== 2);
    }
    for (const { mesh } of surfaces) mesh.visible = false;
    for (const { slot, map, glow, scale } of slots) {
      const { mesh, mat, s, st } = slot;
      mesh.visible = true;
      if (!!mat.map !== !!map || !!mat.emissiveMap !== !!glow) mat.needsUpdate = true;
      mat.map = map;
      mat.emissiveMap = glow;
      mat.emissive.setHex(glow ? 0xffffff : 0);
      mat.emissiveIntensity = st ? (dark ? 1.9 : 0.79) : dark ? 1.25 : 0.52;
      if (!st && s.blend) mat.opacity = clamp(s.color[3] * (scale ?? 1), 0, 1);
    }
  }
  let mainFrame, pendingTextures;
  function prune() {
    for (const [key, t] of cache)
      if (!mainFrame?.active.has(t) && !pendingTextures?.has(t)) {
        t.dispose();
        cache.delete(key);
      }
  }
  function refresh() {
    if (!model) return;
    illumination();
    mainFrame = collect({ visible, signals }, inside);
    bindFrame(mainFrame);
    prune();
    dirty = true;
  }
  function apply(result, idx, light) {
    visible = result.visible;
    signals = result.signals;
    mode = light;
    paint = idx;
    doorMatrices(progress);
    refresh();
  }
  function display(line, destination) {
    route = line;
    dest = destination;
    screen++;
    refresh();
  }
  const ease = (x) => x * x * (3 - 2 * x);
  function doorMatrices(progress) {
    if (!model) return;
    pose(model.meshes, groups, visible, ease(progress));
    dirty = true;
  }

  function doors(v) {
    open = Number(v);
    dirty = true;
  }
  function spin(v) {
    orbit.autoRotate = v;
    orbit.autoRotateSpeed = 0.7;

    dirty = true;
  }
  function move(pos, target, fov, immediate = false) {
    spin(false);
    if (immediate) {
      glide = null;
      camera.position.copy(pos);
      orbit.target.copy(target);
      camera.fov = fov;
      camera.updateProjectionMatrix();
      if (inside) {
        camera.lookAt(orbit.target);
        syncFpFromCamera();
      } else {
        orbit.update();
      }
    } else
      glide = {
        start: performance.now(),
        a: camera.position.clone(),
        b: orbit.target.clone(),
        f: camera.fov,
        pos,
        target,
        fov,
      };
    dirty = true;
  }
  function configureView(interior) {
    inside = interior;
    orbit.enabled = !inside;
    orbit.minDistance = inside ? 0.045 : 0.24;
    orbit.maxPolarAngle = Math.PI * (inside ? 0.96 : 0.55);
    keys.clear();
    dragMode = 0;
    dragId = -1;
    if (inside) spin(false);
  }
  function view(n, immediate = false) {
    if (!model) return;
    configureView(n >= 3);
    refresh();
    const [lo, hi] = model.bounds;
    const [blo, bhi] = model.bodyBounds || model.bounds;
    const target = center.clone();
    target.y *= 0.93;
    if (inside) {
      if (n === 4) {
        // Exact driver camera configured by the vehicle (.bus [add_camera_driver] + [set_camera_std])
        const dv = model.bus.driver_view;
        if (dv) {
          const pos = vec(dv.pos);
          const yaw = -rad(dv.yaw || 0);
          const pitch = rad(dv.pitch || 0);
          const fwd = new V(
            -Math.sin(yaw) * Math.cos(pitch),
            Math.sin(pitch),
            -Math.cos(yaw) * Math.cos(pitch),
          );
          move(pos, pos.clone().addScaledVector(fwd, 1.8), dv.fov || 58, immediate);
          return;
        }
        const pos = model.bus.driver
          ? vec(model.bus.driver)
          : new V(
              (blo[0] + bhi[0]) * 0.5 - 0.67,
              clamp(blo[1] + (bhi[1] - blo[1]) * 0.58, 1.5, 2.3),
              blo[2] + 1.3,
            );
        move(pos, new V(pos.x, pos.y - 0.18, pos.z - 1.5), 58, immediate);
        return;
      }
      // Interior overview: right in the middle of the main passenger cabin, looking forward
      const cx = (blo[0] + bhi[0]) * 0.5;
      const cz = (blo[2] + bhi[2]) * 0.5;
      const drvY = model.bus.driver?.[1];
      const paxRaw = model.bus.pax;
      const paxY = paxRaw && paxRaw[1] >= blo[1] + 1.1 && paxRaw[1] <= bhi[1] - 0.25 ? paxRaw[1] : null;
      const rawY =
        drvY != null && paxY != null
          ? (drvY + paxY) * 0.5
          : drvY != null
            ? drvY + 0.14
            : (paxY ?? blo[1] + (bhi[1] - blo[1]) * 0.62);
      const cy = clamp(rawY, blo[1] + 1.32, bhi[1] - 0.48);
      const pos = new V(cx, cy, cz);
      move(pos, new V(cx, cy - 0.06, cz - 2.5), 64, immediate);
      return;
    }
    const v = n === 2 ? new V(0.05, 1, -0.02) : n === 1 ? new V(-0.78, 0.21, 0.8) : new V(0.82, 0.205, -0.78);
    const dist = Math.max(
      (length * (n === 2 ? 0.54 : 0.452) + 0.49) / (Math.tan(rad(16)) * camera.aspect),
      height * 2.85,
      length * 0.85,
    );
    if (n === 2) {
      v.set(1, 5, 0.01);
      target.y = hi[1];
      move(
        target.clone().addScaledVector(v.normalize(), Math.max(dist, (length * 0.6) / Math.tan(rad(16)))),
        target,
        32,
        immediate,
      );
    } else {
      const offset = length * 0.102 * (n === 1 ? 1 : -1);
      target.z += offset;
      move(target.clone().addScaledVector(v.normalize(), dist), target, 32, immediate);
    }
  }
  // Locations are sorted in bus coordinates so the selected wheel or plate
  // stays selected when the model variant changes or is removed.
  function locations(variable, state, before) {
    if (!model) return [];
    root.updateMatrixWorld();
    return locator.locations(variable, state, before);
  }
  function closest(list, last) {
    return locator.closest(list, camera.position, last);
  }
  function bookmark() {
    return { pos: camera.position.clone(), target: orbit.target.clone(), fov: camera.fov, inside };
  }
  function restore(view) {
    if (!model || !view) return;
    configureView(view.inside);
    refresh();
    move(view.pos, view.target, view.fov);
  }
  function focus(place, angle = 0) {
    if (!place || !model) return;
    if (inside !== place.inside) {
      configureView(place.inside);
      refresh();
    }
    root.updateMatrixWorld();
    const { pos, target, fov } = locator.frame(place, camera.aspect, angle);
    move(pos, target, fov);
  }
  let buffer,
    previewNumber = 0;
  const width = 352,
    thumbHeight = 220;
  const sampleCamera = new T.PerspectiveCamera(37, width / thumbHeight, 0.018, 100);
  function composition(place) {
    if (!place || !model) return null;
    return { ...locator.frame(place, width / thumbHeight, 0, true, true), inside: place.inside };
  }
  // No live camera, canvas or preset updates between awaiting textures and
  // restoring the scene. An offscreen render target keeps the viewport stable.
  async function thumbnail(state, frame, matrix, valid) {
    if (!model || !valid() || !frame) return;
    const local = model;
    const bindings = collect(state, frame.inside, matrix ? ++previewNumber : 0);
    pendingTextures = bindings.active;
    const ready = [...pendingTextures].map((t) => t.userData.ready);
    try {
      await Promise.all(ready);
      if (model !== local || !valid()) return;
      buffer ??= new T.WebGLRenderTarget(width, thumbHeight, { samples: 4, colorSpace: T.SRGBColorSpace });
      sampleCamera.position.copy(frame.pos);
      sampleCamera.fov = frame.fov;
      sampleCamera.lookAt(frame.target);
      sampleCamera.updateProjectionMatrix();
      const pixels = new Uint8Array(width * thumbHeight * 4);
      try {
        bindFrame(bindings);
        pose(model.meshes, groups, state.visible, ease(progress));
        renderer.setRenderTarget(buffer);
        renderer.render(scene, sampleCamera);
        renderer.readRenderTargetPixels(buffer, 0, 0, width, thumbHeight, pixels);
      } finally {
        renderer.setRenderTarget(null);
        bindFrame(mainFrame);
        doorMatrices(progress);
        root.updateMatrixWorld(true);
      }
      const c = document.createElement('canvas');
      c.width = width;
      c.height = thumbHeight;
      const ctx = c.getContext('2d'),
        img = ctx.createImageData(width, thumbHeight);
      const stride = width * 4;
      for (let y = 0; y < thumbHeight; y++)
        img.data.set(pixels.subarray(y * stride, (y + 1) * stride), (thumbHeight - 1 - y) * stride);
      ctx.putImageData(img, 0, 0);
      return c.toDataURL('image/webp', 0.9);
    } finally {
      if (pendingTextures === bindings.active) pendingTextures = null;
      prune();
    }
  }

  function markers(list, choose) {
    pins.replaceChildren();
    points = [];
    // One hotspot per physical location. Controls sharing it are offered
    // together in the detail panel.
    for (const item of list) {
      const a = item.place;
      const point = points.find((o) => o.p.distanceTo(a.p) < 0.17 && o.normal.dot(a.normal) > 0.8);
      if (point) {
        if (!point.items.some((i) => i.name === item.name)) point.items.push(item);
      } else points.push({ items: [item], p: a.p, normal: a.normal });
    }
    for (const point of points) {
      const { items } = point;
      const el = document.createElement('button');
      if (items.length > 1) el.textContent = String(items.length);
      el.className = 'pin' + (items.some((i) => i.changed) ? ' modified' : '');
      el.dataset.tip =
        items
          .slice(0, 4)
          .map((i) => i.tip)
          .join('\n') + (items.length > 4 ? '\n+' + (items.length - 4) : '');
      el.ariaLabel = el.dataset.tip;
      el.onclick = () => choose(items, point.p);
      pins.append(el);
      point.el = el;
    }
    dirty = true;
  }
  function project() {
    if (!points.length) return;
    const w = host.clientWidth,
      h = host.clientHeight,
      placed = [];
    for (const { el, p, normal } of points) {
      const v = p.clone().project(camera);
      let x = ((v.x + 1) * w) / 2,
        y = ((1 - v.y) * h) / 2;
      el.hidden =
        (!inside && camera.position.clone().sub(p).normalize().dot(normal) < -0.03) ||
        v.z > 1 ||
        v.z < -1 ||
        x < 10 ||
        x > w - 10 ||
        y < 15 ||
        y > h - 20;
      if (el.hidden) continue;
      const x0 = x,
        y0 = y;
      for (let j = 1; j < 260 && placed.some((q) => (q.x - x) ** 2 + (q.y - y) ** 2 < 25 ** 2); j++) {
        const a = j * 2.4,
          r = 15 * Math.sqrt(j);
        x = clamp(x0 + Math.cos(a) * r, 14, w - 14);
        y = clamp(y0 + Math.sin(a) * r, 24, h - 45);
      }
      placed.push({ x, y });
      el.style.transform = 'translate(' + Math.round(x) + 'px,' + Math.round(y) + 'px)';
      el.classList.toggle('near-left', x < 135);
      el.classList.toggle('near-right', x > w - 135);
    }
  }
  let prev = 0;
  function frame(now) {
    raf = requestAnimationFrame(frame);
    const dt = clamp((now - prev) / 1000, 0, 0.055);
    prev = now;
    if (document.hidden) return;
    if (glide) {
      const g = glide,
        t = clamp((now - g.start) / 480, 0, 1),
        q = t * t * (3 - 2 * t);
      camera.position.lerpVectors(g.a, g.pos, q);
      orbit.target.lerpVectors(g.b, g.target, q);
      camera.fov = T.MathUtils.lerp(g.f, g.fov, q);
      camera.updateProjectionMatrix();
      if (inside) {
        camera.lookAt(orbit.target);
        syncFpFromCamera();
      }
      if (t === 1) glide = null;
      dirty = true;
    }
    if (inside && model && keys.size) {
      let fwd = 0,
        right = 0,
        lift = 0;
      if (keys.has('KeyW') || keys.has('ArrowUp')) fwd += 1;
      if (keys.has('KeyS') || keys.has('ArrowDown')) fwd -= 1;
      if (keys.has('KeyD') || keys.has('ArrowRight')) right += 1;
      if (keys.has('KeyA') || keys.has('ArrowLeft')) right -= 1;
      if (keys.has('KeyE')) lift += 1;
      if (keys.has('KeyQ')) lift -= 1;
      if (fwd || right || lift) {
        glide = null;
        const step = (keys.has('ShiftLeft') || keys.has('ShiftRight') ? 4.2 : 2.35) * dt;
        const sinY = Math.sin(fpYaw),
          cosY = Math.cos(fpYaw);
        const moveVec = new V(-sinY * fwd + cosY * right, lift * 0.75, -cosY * fwd - sinY * right);
        if (moveVec.lengthSq() > 1e-6) {
          moveVec.normalize().multiplyScalar(step);
          camera.position.add(moveVec);
          clampInsideCabin(camera.position);
          applyFpOrientation();
        }
      }
    }
    if (progress !== open) {
      progress += clamp(open - progress, -dt * 1.05, dt * 1.05);
      doorMatrices(progress);
    }
    if (!inside) orbit.update(dt);
    if (dirty) {
      host.parentElement.classList.toggle(
        'close-up',
        inside || camera.position.distanceTo(center) < length * 0.84,
      );
      renderer.render(scene, camera);
      project();
      dirty = false;
    }
  }
  raf = requestAnimationFrame(frame);

  return {
    build, apply, display, view, night, doors, spin, markers, locations, closest,
    bookmark, restore, focus, composition, thumbnail,
    dispose() {
      cancelAnimationFrame(raf);
      observer.disconnect();
      events.abort();
      orbit.dispose();
      clear();
      buffer?.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      dom.remove();
    },
  };
}
