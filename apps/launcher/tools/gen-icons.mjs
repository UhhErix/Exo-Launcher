#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const USAGE = 'node tools/gen-icons.mjs [--check]   # run from apps/launcher/; --check verifies the checked-in Rust matches the SVG sources';
const APP = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const ASSETS = path.join(APP, 'native-ui/crates/exo-kit/assets/icons');
const OUT_DIR = path.join(APP, 'native-ui/crates/exo-kit/src/icons');
const GENERATED = path.join(OUT_DIR, 'generated.rs');
const SOURCES = path.join(OUT_DIR, 'sources.rs');

if (process.argv.includes('--help')) {
  console.log(USAGE);
  process.exit(0);
}

const fnv = (text) => {
  let h = 0xcbf29ce484222325n;
  for (let i = 0; i < text.length; i++) {
    h ^= BigInt(text.charCodeAt(i));
    h = (h * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return h.toString(16).padStart(16, '0');
};
const read = (p) => fs.readFileSync(p, 'utf8').replace(/\r\n/g, '\n');
const num = (v) => Number(v || 0);
const fmt = (n) => {
  const v = Math.round(n * 1000) / 1000;
  return Object.is(v, -0) ? '0' : String(v);
};
const attrs = (raw) => Object.fromEntries([...raw.matchAll(/([a-zA-Z-]+)="([^"]*)"/g)].map((m) => [m[1], m[2]]));

function parseNodes(src) {
  const roots = [];
  const stack = [roots];
  let i = 0;
  while (i < src.length) {
    const lt = src.indexOf('<', i);
    if (lt < 0) break;
    const gt = src.indexOf('>', lt);
    if (gt < 0) break;
    i = gt + 1;
    const raw = src.slice(lt, gt + 1);
    if (raw.startsWith('</')) {
      if (stack.length > 1) stack.pop();
      continue;
    }
    const tag = raw.match(/^<\s*([a-zA-Z]+)/)?.[1];
    if (!tag) continue;
    const node = { tag, a: attrs(raw), children: [], raw };
    stack[stack.length - 1].push(node);
    if (!raw.trimEnd().endsWith('/>')) stack.push(node.children);
  }
  return roots;
}

const circlePath = (cx, cy, r) => `M${fmt(cx - r)} ${fmt(cy)}a${fmt(r)} ${fmt(r)} 0 1 0 ${fmt(2 * r)} 0a${fmt(r)} ${fmt(r)} 0 1 0 ${fmt(-2 * r)} 0Z`;
const rectPath = (a) => {
  const x = num(a.x), y = num(a.y), w = num(a.width), h = num(a.height);
  const r = Math.min(num(a.rx), w / 2, h / 2);
  return r > 0
    ? `M${fmt(x + r)} ${fmt(y)}h${fmt(w - 2 * r)}a${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(r)} ${fmt(r)}v${fmt(h - 2 * r)}a${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(-r)} ${fmt(r)}h${fmt(-(w - 2 * r))}a${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(-r)} ${fmt(-r)}v${fmt(-(h - 2 * r))}a${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(r)} ${fmt(-r)}Z`
    : `M${fmt(x)} ${fmt(y)}h${fmt(w)}v${fmt(h)}h${fmt(-w)}Z`;
};
const linePath = (a) => `M${fmt(num(a.x1))} ${fmt(num(a.y1))}L${fmt(num(a.x2))} ${fmt(num(a.y2))}`;
const pointsPath = (a, close) => {
  const p = (a.points || '').match(/-?\d*\.?\d+/g)?.map(Number) || [];
  const parts = [];
  for (let i = 0; i + 1 < p.length; i += 2) parts.push(`${i ? 'L' : 'M'}${fmt(p[i])} ${fmt(p[i + 1])}`);
  return parts.join('') + (close ? 'Z' : '');
};
function nodePath(n) {
  const a = n.a;
  switch (n.tag) {
    case 'path': return a.d || '';
    case 'circle': return circlePath(num(a.cx), num(a.cy), num(a.r));
    case 'rect': return rectPath(a);
    case 'line': return linePath(a);
    case 'polyline': return pointsPath(a, false);
    case 'polygon': return pointsPath(a, true);
    case 'g': return n.children.map(nodePath).join('');
    default: return '';
  }
}

function arcPoints(x1, y1, rx, ry, phi, large, sweep, x2, y2) {
  rx = Math.abs(rx); ry = Math.abs(ry);
  if (rx < 1e-9 || ry < 1e-9) return [[x2, y2]];
  const rad = phi * Math.PI / 180, cs = Math.cos(rad), sn = Math.sin(rad);
  const dx2 = (x1 - x2) / 2, dy2 = (y1 - y2) / 2;
  const x1p = cs * dx2 + sn * dy2, y1p = -sn * dx2 + cs * dy2;
  const lam = (x1p / rx) ** 2 + (y1p / ry) ** 2;
  if (lam > 1) { rx *= Math.sqrt(lam); ry *= Math.sqrt(lam); }
  const num0 = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
  const den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
  const co = Math.sqrt(Math.max(0, num0 / Math.max(den, 1e-12))) * (large === sweep ? -1 : 1);
  const cxp = co * rx * y1p / ry, cyp = co * -ry * x1p / rx;
  const cx = cs * cxp - sn * cyp + (x1 + x2) / 2, cy = sn * cxp + cs * cyp + (y1 + y2) / 2;
  const ang = (ux, uy, vx, vy) => {
    const dot = ux * vx + uy * vy, len = Math.hypot(ux, uy) * Math.hypot(vx, vy);
    const a = Math.acos(Math.max(-1, Math.min(1, dot / Math.max(len, 1e-12))));
    return ux * vy - uy * vx < 0 ? -a : a;
  };
  const t1 = ang(1, 0, (x1p - cxp) / rx, (y1p - cyp) / ry);
  let dt = ang((x1p - cxp) / rx, (y1p - cyp) / ry, (-x1p - cxp) / rx, (-y1p - cyp) / ry);
  if (!sweep && dt > 0) dt -= 2 * Math.PI;
  if (sweep && dt < 0) dt += 2 * Math.PI;
  const steps = Math.max(6, Math.ceil(Math.abs(dt) / 0.14));
  const out = [];
  for (let i = 1; i <= steps; i++) {
    const t = t1 + dt * i / steps;
    const px = rx * Math.cos(t), py = ry * Math.sin(t);
    out.push([cs * px - sn * py + cx, sn * px + cs * py + cy]);
  }
  return out;
}

function samplePath(d) {
  const tk = d.match(/[MmLlHhVvCcSsQqTtAaZz]|[-+]?(?:\d*\.\d+|\d+\.?)(?:[eE][-+]?\d+)?/g) || [];
  const subs = [];
  let cur = null, x = 0, y = 0, sx = 0, sy = 0, cmd = '', prev = '', k = 0;
  let lastC2 = null, lastQ = null;
  const push = (px, py) => { if (!cur) return; const last = cur[cur.length - 1]; if (!last || Math.hypot(px - last[0], py - last[1]) > 1e-6) cur.push([px, py]); };
  const sample = (x1, y1, x2, y2, c1, c2, c3, c4) => {
    const len = Math.hypot(x2 - x1, y2 - y1) + (c1 === undefined ? 0 : Math.hypot(c1 - x1, c2 - y1) + Math.hypot(c3 !== undefined ? c3 - x1 : c1 - x1, c4 !== undefined ? c4 - y1 : c2 - y1) + Math.hypot(x2 - (c3 ?? c1), y2 - (c4 ?? c2)));
    const steps = Math.max(2, Math.ceil(len / 0.18));
    for (let i = 1; i <= steps; i++) {
      const t = i / steps, u = 1 - t;
      if (c1 === undefined) push(x1 + (x2 - x1) * t, y1 + (y2 - y1) * t);
      else if (c3 === undefined) push(u * u * x1 + 2 * u * t * c1 + t * t * x2, u * u * y1 + 2 * u * t * c2 + t * t * y2);
      else push(u ** 3 * x1 + 3 * u * u * t * c1 + 3 * u * t * t * c3 + t ** 3 * x2, u ** 3 * y1 + 3 * u * u * t * c2 + 3 * u * t * t * c4 + t ** 3 * y2);
    }
  };
  while (k < tk.length) {
    const t = tk[k];
    if (/[A-Za-z]/.test(t)) { cmd = t; k++; if (cmd === 'Z' || cmd === 'z') { if (cur) { push(sx, sy); subs.push(cur); cur = null; } x = sx; y = sy; prev = cmd; continue; } }
    const rel = cmd === cmd.toLowerCase();
    const v = () => Number(tk[k++]);
    switch (cmd.toUpperCase()) {
      case 'M': {
        const nx = rel ? x + v() : v(), ny = rel ? y + v() : v();
        if (cur) subs.push(cur);
        cur = [[nx, ny]]; x = sx = nx; y = sy = ny;
        if (rel) cmd = 'l'; else cmd = 'L';
        break;
      }
      case 'L': { const nx = rel ? x + v() : v(), ny = rel ? y + v() : v(); sample(x, y, nx, ny); x = nx; y = ny; break; }
      case 'H': { const nx = rel ? x + v() : v(); sample(x, y, nx, y); x = nx; break; }
      case 'V': { const ny = rel ? y + v() : v(); sample(x, y, x, ny); y = ny; break; }
      case 'C': {
        const c1x = rel ? x + v() : v(), c1y = rel ? y + v() : v(), c2x = rel ? x + v() : v(), c2y = rel ? y + v() : v(), nx = rel ? x + v() : v(), ny = rel ? y + v() : v();
        sample(x, y, nx, ny, c1x, c1y, c2x, c2y); x = nx; y = ny; break;
      }
      case 'S': {
        const c2x = rel ? x + v() : v(), c2y = rel ? y + v() : v(), nx = rel ? x + v() : v(), ny = rel ? y + v() : v();
        const smooth = prev.toUpperCase() === 'C' || prev.toUpperCase() === 'S';
        const c1x = smooth && lastC2 ? 2 * x - lastC2[0] : x;
        const c1y = smooth && lastC2 ? 2 * y - lastC2[1] : y;
        sample(x, y, nx, ny, c1x, c1y, c2x, c2y); lastC2 = [c2x, c2y]; x = nx; y = ny; break;
      }
      case 'Q': {
        const qx = rel ? x + v() : v(), qy = rel ? y + v() : v(), nx = rel ? x + v() : v(), ny = rel ? y + v() : v();
        sample(x, y, nx, ny, x + 2 * (qx - x) / 3, y + 2 * (qy - y) / 3, x + 2 * (nx - qx) / 3, y + 2 * (ny - qy) / 3); x = nx; y = ny; break;
      }
      case 'T': {
        const nx = rel ? x + v() : v(), ny = rel ? y + v() : v();
        const smooth = prev.toUpperCase() === 'Q' || prev.toUpperCase() === 'T';
        const qx = smooth && lastQ ? 2 * x - lastQ[0] : x;
        const qy = smooth && lastQ ? 2 * y - lastQ[1] : y;
        sample(x, y, nx, ny, x + 2 * (qx - x) / 3, y + 2 * (qy - y) / 3, x + 2 * (nx - qx) / 3, y + 2 * (ny - qy) / 3);
        lastQ = [qx, qy]; x = nx; y = ny; break;
      }
      case 'A': {
        const rx = v(), ry = v(), phi = v(), large = !!v(), sweep = !!v(), nx = rel ? x + v() : v(), ny = rel ? y + v() : v();
        for (const p of arcPoints(x, y, rx, ry, phi, large, sweep, nx, ny)) push(p[0], p[1]);
        x = nx; y = ny; break;
      }
      default: k++;
    }
    prev = cmd;
  }
  if (cur && cur.length > 1) subs.push(cur);
  return subs;
}

function strokeOutline(d, width) {
  const r = width / 2;
  let out = '';
  for (const pts of samplePath(d)) {
    if (pts.length < 2) continue;
    const closed = Math.hypot(pts[0][0] - pts[pts.length - 1][0], pts[0][1] - pts[pts.length - 1][1]) < 1e-4;
    const p = closed ? pts.slice(0, -1) : pts;
    if (p.length < 2) continue;
    const left = [], right = [];
    for (let i = 0; i < p.length; i++) {
      const a = p[Math.max(0, i - 1)], b = p[Math.min(p.length - 1, i + 1)];
      const len = Math.hypot(b[0] - a[0], b[1] - a[1]) || 1;
      const nx = -(b[1] - a[1]) / len, ny = (b[0] - a[0]) / len;
      left.push([p[i][0] + nx * r, p[i][1] + ny * r]);
      right.push([p[i][0] - nx * r, p[i][1] - ny * r]);
    }
    const path = (list) => list.map((q, i) => `${i ? 'L' : 'M'}${fmt(q[0])} ${fmt(q[1])}`).join('');
    if (closed) out += path(left) + path([...right].reverse()) + 'Z';
    else {
      const b = left[0], f = right[right.length - 1];
      out += path([b, ...left.slice(1)]) + `A${fmt(r)} ${fmt(r)} 0 0 1 ${fmt(f[0])} ${fmt(f[1])}` + [...right.slice(0, -1)].reverse().map((q) => `L${fmt(q[0])} ${fmt(q[1])}`).join('') + `A${fmt(r)} ${fmt(r)} 0 0 0 ${fmt(b[0])} ${fmt(b[1])}Z`;
    }
  }
  return out;
}

function body(svg) {
  const inner = svg.match(/<svg[^>]*>([\s\S]*?)<\/svg>/s)?.[1] ?? '';
  const nodes = parseNodes(inner);
  const strokeWidth = num(svg.match(/\sstroke-width="([^"]+)"/)?.[1] || 2);
  const maskNode = nodes.find((n) => n.tag === 'mask');
  if (!maskNode) return `<g fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round">${inner.replaceAll('stroke-width="2"', 'stroke-width="1"').replaceAll('stroke-width="1.75"', 'stroke-width="1"')}</g>`;
  const painted = nodes.find((n) => n.tag === 'g' && Object.values(n.a).some((v) => v.startsWith('url(#')));
  if (!painted) throw new Error('mask without a painted group');
  const knockouts = [];
  const collectKnockouts = (list) => {
    for (const n of list) {
      if (n.tag === 'rect' && n.a.fill === '#fff') continue;
      if (n.tag === 'path' || n.tag === 'circle' || n.tag === 'polygon' || n.tag === 'polyline' || n.tag === 'line') knockouts.push(strokeOutline(nodePath(n), num(n.a['stroke-width'] || strokeWidth)));
      else collectKnockouts(n.children);
    }
  };
  collectKnockouts(maskNode.children);
  const silhouette = nodePath(painted);
  const extras = nodes.filter((n) => n !== maskNode && n !== painted).map(nodePath).filter(Boolean).join('');
  return `<g fill="none" stroke="currentColor" stroke-width="1" stroke-linecap="round" stroke-linejoin="round"><path d="${silhouette}${knockouts.join('')}" fill="currentColor" stroke="none" fill-rule="evenodd"/>${extras ? `<path d="${extras}"/>` : ''}</g>`;
}

const names = fs.readdirSync(ASSETS).filter((f) => f.endsWith('.svg') && !f.endsWith('-fill.svg')).map((f) => f.slice(0, -4)).sort();
const map = JSON.parse(read(path.join(ASSETS, 'rust-map.json')));
const glyphs = [];
const used = new Set();
const symbols = {};
const snake = (s) => s.replaceAll('-', '_');
for (const name of names) {
  for (const fill of [false, true]) {
    const glyph = name + (fill ? '-fill' : '');
    const svg = read(path.join(ASSETS, `${glyph}.svg`));
    const small = read(path.join(ASSETS, '16', `${glyph}.svg`));
    const tag = `ICON_EXO_${snake(glyph).toUpperCase()}`;
    symbols[glyph] = { large: `${tag}_20`, small: `${tag}_16` };
    glyphs.push({ tag: `${tag}_20`, name: `exo-${glyph}-20`, view: 20, body: body(svg) });
    glyphs.push({ tag: `${tag}_16`, name: `exo-${glyph}-16`, view: 16, body: body(small) });
  }
}
const fns = [];
for (const [fn, glyph] of Object.entries(map)) {
  if (!symbols[glyph]) throw new Error(`unknown glyph ${glyph} for ${fn}`);
  fns.push({ fn, ...symbols[glyph] });
  used.add(glyph);
}
for (const name of names) {
  for (const fill of [false, true]) {
    const glyph = name + (fill ? '-fill' : '');
    if (used.has(glyph)) continue;
    fns.push({ fn: `icon_${snake(name)}${fill ? '_filled' : ''}`, ...symbols[glyph] });
  }
}
fns.sort((a, b) => a.fn.localeCompare(b.fn));
if (new Set(fns.map((f) => f.fn)).size !== fns.length) throw new Error('duplicate function name');

const digest = fnv([read(path.join(ASSETS, 'rust-map.json')), ...glyphs.map((g) => g.body)].join('\n'));
const lines = [
  `// Generated from tools/gen-icons.mjs ${digest}`,
  '',
  'use super::weighted;',
  'use rune::{Color, El, Icon, icon};',
  '',
];
for (const g of glyphs) lines.push(`glyph!(${g.tag}, "${g.name}", ${g.view}.0, r#"${g.body}"#);`);
lines.push('', 'pub static GLYPHS: &[(&str, &Icon, &Icon)] = &[');
for (const name of names) {
  for (const fill of [false, true]) {
    const s = symbols[name + (fill ? '-fill' : '')];
    lines.push(`    ("${name}${fill ? '-fill' : ''}", &${s.small}, &${s.large}),`);
  }
}
lines.push('];', '');
for (const f of fns) lines.push(`icon_fn!(${f.fn}, ${f.small}, ${f.large});`);
lines.push('', 'pub type IconFn = fn(f32, Color) -> El;', 'pub static ICON_FNS: &[(&str, IconFn)] = &[');
for (const f of fns) lines.push(`    ("${f.fn}", ${f.fn}),`);
lines.push('];', '');
const generated = lines.join('\n');

const sourceFiles = ['rust-map.json', 'icons.yaml', 'motion.yaml', ...names.flatMap((n) => [`${n}.svg`, `${n}-fill.svg`, `16/${n}.svg`, `16/${n}-fill.svg`])].sort();
const sourceLines = [
  `// Generated from tools/gen-icons.mjs ${digest}`,
  '',
  '#[cfg(test)]',
  `pub const GENERATED_FNV: u64 = 0x${fnv(generated)};`,
  '',
  '#[cfg(test)]',
  'pub static SOURCES: &[(&str, &str, u64)] = &[',
  ...sourceFiles.map((f) => `    ("${f}", include_str!("../../assets/icons/${f}"), 0x${fnv(read(path.join(ASSETS, f)))}),`),
  '];',
  '',
];
const sources = sourceLines.join('\n');

if (process.argv.includes('--check')) {
  const bad = [];
  if (!fs.existsSync(GENERATED) || read(GENERATED) !== generated) bad.push('generated.rs');
  if (!fs.existsSync(SOURCES) || read(SOURCES) !== sources) bad.push('sources.rs');
  if (bad.length) { console.error(`out of date: ${bad.join(', ')}`); process.exit(1); }
  console.log(`icons up to date (${glyphs.length} glyphs, ${fns.length} functions)`);
  process.exit(0);
}

fs.mkdirSync(OUT_DIR, { recursive: true });
fs.writeFileSync(GENERATED, generated);
fs.writeFileSync(SOURCES, sources);
console.log(`wrote ${glyphs.length} glyphs and ${fns.length} functions to ${path.relative(APP, GENERATED)}`);
