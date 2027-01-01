'use strict';
/* The site map: one orthographic camera over one made-up 3D site. Canvas, no library. */
(function () {
  /* every place is in metres on the site; a rack front has 50 units per U and a frame of 40 above and below */
  var M = window.Model, RW = M.RW, RD = M.RD, RK = 0.005, HW = 640;
  function high(rack) { return 80 + rack.size * 50; }
  var FONT = '"Helvetica Neue", Arial, "Segoe UI", sans-serif';
  var still = window.matchMedia('(prefers-reduced-motion: reduce)');
  var WORD = { ok: 'OK', warn: 'Warning', crit: 'Critical', unk: 'Unreachable', ack: 'Acknowledged', off: 'Maintenance', none: 'Not monitored' };
  var RANK = { none: 0, ok: 1, off: 2, unk: 3, ack: 4, warn: 5, crit: 6 };
  function worst(ids) { var w = 'none'; ids.forEach(function (i) { var s = M.state(i); if (RANK[s] > RANK[w]) w = s; }); return w; }
  /* nothing to look at: no mark that asks for attention */
  function calm(st) { return st === 'ok' || st === 'none' || st === 'off'; }
  window.__minText = 999;

  function T(ctx, s, x, y, px, o) {
    o = o || {};
    ctx.font = (o.w || 500) + ' ' + px + 'px ' + FONT;
    ctx.textAlign = o.a || 'left'; ctx.textBaseline = o.b || 'middle';
    if (o.c) ctx.fillStyle = o.c;
    if (o.max && ctx.measureText(s).width > o.max) { while (s.length > 1 && ctx.measureText(s + '…').width > o.max) s = s.slice(0, -1); s += '…'; }
    if (px < window.__minText && ctx.globalAlpha > 0.5) window.__minText = px;
    ctx.fillText(s, x, y);
  }
  function width(ctx, s, px, w) { ctx.font = (w || 500) + ' ' + px + 'px ' + FONT; return ctx.measureText(s).width; }

  /* shape per state, so colour is never the only sign */
  function shape(ctx, st, x, y, r, col, ink) {
    ctx.beginPath();
    if (st === 'warn') { ctx.moveTo(x, y - r * 1.25); ctx.lineTo(x + r * 1.2, y + r * .85); ctx.lineTo(x - r * 1.2, y + r * .85); ctx.closePath(); }
    else if (st === 'crit') { ctx.moveTo(x, y - r * 1.3); ctx.lineTo(x + r * 1.3, y); ctx.lineTo(x, y + r * 1.3); ctx.lineTo(x - r * 1.3, y); ctx.closePath(); }
    else if (st === 'unk') ctx.rect(x - r * .9, y - r * .9, r * 1.8, r * 1.8);
    else ctx.arc(x, y, r, 0, 7);
    if (st === 'none' || st === 'off') { ctx.fillStyle = ink; ctx.fill(); ctx.lineWidth = Math.max(1, r * .3); ctx.strokeStyle = col; ctx.stroke(); if (st === 'off' && r >= 4) { ctx.fillStyle = col; ctx.fillRect(x - r * .4, y - r * .4, r * .25, r * .8); ctx.fillRect(x + r * .15, y - r * .4, r * .25, r * .8); } }
    else if (st === 'unk') { ctx.fillStyle = ink; ctx.fill(); ctx.lineWidth = Math.max(1.5, r * .35); ctx.strokeStyle = col; ctx.stroke(); }
    else { ctx.fillStyle = col; ctx.fill(); }
    if (r >= 5 && (st === 'crit' || st === 'warn')) { ctx.fillStyle = ink; ctx.fillRect(x - r * .14, y - r * .62, r * .28, r * .72); ctx.fillRect(x - r * .14, y + r * .28, r * .28, r * .28); }
    if (r >= 5 && st === 'ack') { ctx.strokeStyle = ink; ctx.lineWidth = r * .25; ctx.beginPath(); ctx.moveTo(x - r * .5, y); ctx.lineTo(x - r * .1, y + r * .4); ctx.lineTo(x + r * .55, y - r * .35); ctx.stroke(); }
  }

  /* small glyph for a kind of floor device, in a box of half size r */
  function glyph(ctx, type, x, y, r, col) {
    ctx.strokeStyle = col; ctx.fillStyle = col; ctx.lineWidth = Math.max(1, r * .18); ctx.beginPath();
    var i;
    if (type === 'ap') { for (i = 1; i <= 3; i++) { ctx.beginPath(); ctx.arc(x, y + r * .5, r * .42 * i, Math.PI * 1.25, Math.PI * 1.75); ctx.stroke(); } ctx.fillRect(x - r * .14, y + r * .36, r * .28, r * .28); return; }
    if (type === 'printer') { ctx.rect(x - r * .75, y - r * .2, r * 1.5, r * .75); ctx.rect(x - r * .45, y - r * .75, r * .9, r * .55); ctx.rect(x - r * .45, y + r * .25, r * .9, r * .5); }
    else if (type === 'camera') { ctx.rect(x - r * .8, y - r * .45, r * 1.6, r); ctx.moveTo(x + r * .3, y + r * .05); ctx.arc(x, y + r * .05, r * .3, 0, 7); }
    else if (type === 'door') { ctx.rect(x - r * .5, y - r * .8, r, r * 1.6); ctx.moveTo(x + r * .25, y); ctx.lineTo(x + r * .12, y); }
    else if (type === 'sensor') { ctx.arc(x, y + r * .4, r * .32, 0, 7); ctx.moveTo(x, y + r * .1); ctx.lineTo(x, y - r * .75); }
    else if (type === 'label') { ctx.moveTo(x - r * .75, y - r * .5); ctx.lineTo(x + r * .3, y - r * .5); ctx.lineTo(x + r * .8, y); ctx.lineTo(x + r * .3, y + r * .5); ctx.lineTo(x - r * .75, y + r * .5); ctx.closePath(); }
    else if (type === 'plc') { ctx.rect(x - r * .5, y - r * .5, r, r); for (i = -1; i <= 1; i++) { ctx.moveTo(x - r * .8, y + i * r * .32); ctx.lineTo(x - r * .5, y + i * r * .32); ctx.moveTo(x + r * .5, y + i * r * .32); ctx.lineTo(x + r * .8, y + i * r * .32); } }
    else if (type === 'pc' || type === 'tv') { ctx.rect(x - r * .8, y - r * .65, r * 1.6, r); ctx.moveTo(x - r * .4, y + r * .7); ctx.lineTo(x + r * .4, y + r * .7); }
    else if (type !== 'phone') { for (i = -1; i <= 1; i++) ctx.rect(x - r * .75, y + i * r * .5 - r * .2, r * 1.5, r * .4); }
    else { ctx.rect(x - r * .75, y - r * .1, r * 1.5, r * .7); ctx.moveTo(x - r * .75, y - r * .35); ctx.quadraticCurveTo(x, y - r * .85, x + r * .75, y - r * .35); }
    ctx.stroke();
  }

  /* ---- rack front, in local units: 640 wide, 2180 high, 50 per U ---- */
  function unitTop(u, h, of) { return 40 + ((of || 42) - (u + h - 1)) * 50; }
  var FACE = { patch: '#3a3e44', switch: '#252a31', firewall: '#303640', router: '#2a333d', server: '#31363d', blade: '#33383f', storage: '#2d3239', ups: '#1f2226', kvm: '#383c42', blank: '#191b1f' };
  function drawFront(ctx, rack, uPx, stateOf) {
    var i, j, k, HH = high(rack);
    ctx.fillStyle = '#0b0c0e'; ctx.fillRect(0, 0, HW, HH);
    ctx.fillStyle = '#2b2e33'; ctx.fillRect(0, 0, 58, HH); ctx.fillRect(602, 0, 38, HH); ctx.fillRect(0, 0, HW, 38); ctx.fillRect(0, HH - 38, HW, 38);
    if (uPx >= 7) { ctx.fillStyle = '#0b0c0e'; for (i = 0; i < rack.size * 3; i++) { ctx.fillRect(46, 47 + i * 16.66, 7, 6); ctx.fillRect(607, 47 + i * 16.66, 7, 6); } }
    rack.units.forEach(function (n) {
      var y = unitTop(n.u, n.h, n.of), h = n.h * 50, st = n.id ? stateOf(n.id) : 'none', dead = st === 'unk' || st === 'none' || (st === 'crit' && n.type === 'switch');
      ctx.fillStyle = FACE[n.type] || '#33383f'; ctx.fillRect(60, y + 2, 540, h - 4);
      if (n.type === 'blank') { if (uPx >= 7) { ctx.fillStyle = '#23262b'; for (i = 0; i < n.h; i++) ctx.fillRect(90, y + 23 + i * 50, 480, 4); } return; }
      ctx.fillStyle = 'rgba(255,255,255,.16)'; ctx.fillRect(60, y + 2, 540, 3);
      var on = dead ? '#3c4046' : '#5fd068';
      if (uPx < 7) { ctx.fillStyle = n.type === 'patch' || n.type === 'kvm' ? '#5a626d' : '#8a939f'; ctx.fillRect(75, y + 7, 510, h - 14); ctx.fillStyle = dead ? '#3c4046' : '#6dff7a'; ctx.fillRect(420, y + 10, 130, h - 20); return; }
      if (uPx >= 10) { ctx.fillStyle = '#9aa0a8'; ctx.fillRect(65, y + h / 2 - 4, 8, 8); ctx.fillRect(587, y + h / 2 - 4, 8, 8); }
      if (n.type === 'patch' || n.type === 'switch') {
        var rows = n.type === 'switch' ? 2 : 1, cols = n.type === 'switch' ? 24 : 24, ph = rows === 2 ? Math.min(19, h * .36) : 22, py = y + (h - rows * ph - (rows - 1) * 4) / 2;
        for (j = 0; j < rows; j++) for (i = 0; i < cols; i++) {
          var px = 245 + i * 11.2 + Math.floor(i / 6) * 7;
          ctx.fillStyle = '#0a0b0d'; ctx.fillRect(px, py + j * (ph + 4), 9, ph);
          if (n.type === 'patch') { ctx.fillStyle = '#7b8189'; ctx.fillRect(px, py + j * (ph + 4), 9, 3); if ((i * 7 + n.u) % 3 !== 0) { ctx.fillStyle = (i + n.u) % 2 ? '#4d6d9c' : '#b9bec6'; ctx.fillRect(px + 2, py + 7, 5, ph - 7); } }
          else if (!dead && (i * 5 + j * 3 + n.u) % 7 !== 0) { ctx.fillStyle = on; ctx.fillRect(px + 2, py + j * (ph + 4) + (j ? ph - 5 : 2), 5, 3); }
        }
        if (n.type === 'switch') for (i = 0; i < 2; i++) { ctx.fillStyle = '#0a0b0d'; ctx.fillRect(545 + i * 20, y + h / 2 - 12, 16, 24); ctx.fillStyle = on; ctx.fillRect(549 + i * 20, y + h / 2 + 5, 8, 4); }
      } else if (n.type === 'router' || n.type === 'firewall') {
        ctx.fillStyle = n.type === 'firewall' ? '#c9ced6' : '#5b6673'; ctx.fillRect(232, y + 8, 10, h - 16);
        ctx.fillStyle = '#10161c'; ctx.fillRect(258, y + 9, 92, h - 18); ctx.fillStyle = dead ? '#3c4046' : '#8fc7ff'; ctx.fillRect(266, y + h / 2 - 7, 62, 4); ctx.fillRect(266, y + h / 2 + 4, 40, 4);
        for (i = 0; i < 8; i++) { ctx.fillStyle = '#0a0b0d'; ctx.fillRect(372 + i * 22, y + h / 2 - 11, 17, 22); ctx.fillStyle = on; if (i < (n.type === 'router' ? 3 : 6)) ctx.fillRect(376 + i * 22, y + h / 2 - 9, 8, 4); }
        ctx.fillStyle = on; ctx.fillRect(566, y + h / 2 - 5, 10, 10);
      } else if (n.type === 'server' || n.type === 'storage') {
        var br = n.h >= 2 ? n.h : 1, bc = n.type === 'storage' ? 6 : 8, bw = 300 / bc, bh = (h - 14) / br;
        for (j = 0; j < br; j++) for (i = 0; i < bc; i++) {
          var bx = 240 + i * bw, by = y + 7 + j * bh;
          ctx.fillStyle = '#121417'; ctx.fillRect(bx + 2, by + 2, bw - 4, bh - 4);
          ctx.fillStyle = '#6d737b'; ctx.fillRect(bx + 5, by + 5, bw - 10, 4);
          k = st === 'crit' && n.virt && i === 2 && j === 0;
          ctx.fillStyle = k ? '#ff4d45' : on; ctx.fillRect(bx + bw - 12, by + bh - 11, 6, 5);
        }
        ctx.strokeStyle = '#c3c8cf'; ctx.lineWidth = 4; ctx.beginPath(); ctx.arc(566, y + h / 2, 12, 0, 7); ctx.stroke(); ctx.fillStyle = on; ctx.fillRect(561, y + h / 2 - 5, 10, 10);
      } else if (n.type === 'blade') {
        for (i = 0; i < 8; i++) {
          var sx = 238 + i * 44;
          ctx.fillStyle = '#1c1f23'; ctx.fillRect(sx, y + 12, 40, h - 24); ctx.fillStyle = '#7d838b'; ctx.fillRect(sx + 7, y + 22, 26, 8); ctx.fillRect(sx + 7, y + h - 34, 26, 8);
          ctx.fillStyle = on; ctx.fillRect(sx + 16, y + h - 58, 8, 8); ctx.fillStyle = '#0a0b0d'; for (j = 0; j < 8; j++) ctx.fillRect(sx + 7, y + 48 + j * 18, 26, 7);
        }
      } else if (n.type === 'ups') {
        ctx.fillStyle = '#08151d'; ctx.fillRect(245, y + 16, 150, h - 32);
        var bat = st === 'warn';
        ctx.fillStyle = bat ? '#ffb74d' : (dead ? '#3c4046' : '#6fd0ff'); for (i = 0; i < 10; i++) if (i < (bat ? 7 : 10)) ctx.fillRect(255 + i * 13, y + h - 36, 10, 10);
        ctx.fillRect(255, y + 28, bat ? 60 : 110, 8);
        ctx.fillStyle = '#0a0b0d'; for (i = 0; i < 16; i++) ctx.fillRect(415 + i * 10.5, y + 16, 5, h - 32);
      } else if (n.type !== 'kvm') { /* a kind without a picture of its own: vents and a light */
        ctx.fillStyle = '#0a0b0d'; for (i = 0; i < 20; i++) ctx.fillRect(245 + i * 14, y + 12, 6, h - 24); ctx.fillStyle = on; ctx.fillRect(560, y + h / 2 - 5, 10, 10);
      } else { ctx.fillStyle = '#0a0b0d'; ctx.fillRect(245, y + h / 2 - 8, 250, 16); ctx.fillStyle = '#b5bac1'; ctx.fillRect(260, y + h / 2 - 4, 220, 8); ctx.fillStyle = on; ctx.fillRect(560, y + h / 2 - 5, 10, 10); }
    });
    /* power strips and the like on the side rails */
    rack.side.forEach(function (n) { if (n.at !== 'left' && n.at !== 'right') return; var x = n.at === 'left' ? 2 : 624, s = stateOf(n.id); ctx.fillStyle = s === 'ok' ? '#6b7480' : '#b3261e'; ctx.fillRect(x, 60, 14, HH - 120); ctx.fillStyle = '#0a0b0d'; for (i = 80; i < HH - 90; i += 60) ctx.fillRect(x + 3, i, 8, 30); });
  }
  /* numbers and names in screen space over a straight rack front; at(u,v) gives the screen point */
  function rackText(ctx, rack, at, uPx, min, stateOf) {
    var i, p;
    var every = uPx >= min ? 1 : (uPx * 5 >= min * 1.15 ? 5 : 0);
    if (every) for (i = 1; i <= rack.size; i++) { if (every === 5 && i % 5 && i !== 1) continue; p = at(29, 40 + (rack.size - i) * 50 + 25); T(ctx, String(i), p[0], p[1], min, { a: 'center', c: '#c6cad0' }); }
    if (uPx < min * 1.02) return;
    rack.units.forEach(function (n) {
      if (!n.id) return;
      var y = unitTop(n.u, n.h, n.of), a = at(70, y + 2), b = at(232, y + n.h * 50 - 2), w = b[0] - a[0], h = b[1] - a[1];
      var fs = Math.max(min, Math.min(min * 1.5, h * .5));
      var two = n.h > 1 && h > fs * 2.5;
      var sub = n.virt || n.kind, nw = width(ctx, n.name, fs, 800);
      if (nw > w - fs * .5) fs = Math.max(min, fs * (w - fs * .5) / nw);
      var lw = Math.max(w, width(ctx, n.name, fs, 800) + fs * .5, two ? width(ctx, sub, Math.max(min, fs * .8)) + fs * .5 : 0);
      ctx.fillStyle = '#eef0f2'; ctx.fillRect(a[0], a[1] + (h - Math.min(h, two ? fs * 2.6 : fs * 1.25)) / 2, lw, Math.min(h, two ? fs * 2.6 : fs * 1.25));
      T(ctx, n.name, a[0] + fs * .25, a[1] + h / 2 - (two ? fs * .55 : 0), fs, { w: 800, c: '#000' });
      var ns = stateOf ? stateOf(n.id) : 'ok';
      if (n.type === 'ups' && ns !== 'ok' && n.h > 1) { var l0 = at(245, y + 40), l1 = at(395, y + n.h * 50 - 48); T(ctx, 'ON BATTERY', (l0[0] + l1[0]) / 2, (l0[1] + l1[1]) / 2, Math.max(min, Math.min(min * 1.6, (l1[0] - l0[0]) / 7.5)), { a: 'center', w: 800, c: '#ffb74d', max: l1[0] - l0[0] }); }
      if (two) T(ctx, sub, a[0] + fs * .25, a[1] + h / 2 + fs * .65, Math.max(min, fs * .8), { c: '#333' });
    });
  }

  function SiteMap(box, opt) {
    var self = this;
    opt = opt || {};
    this.box = box; this.min = opt.minFont || 12; this.u = Math.max(1, this.min / 15);
    this.onNav = opt.onNav || function () {}; this.insets = { l: 0, r: 0, t: 0, b: 0 }; this.path = []; this.frames = [];
    this.c1 = document.createElement('canvas'); this.c2 = document.createElement('canvas');
    [this.c1, this.c2].forEach(function (c) { c.style.position = 'absolute'; c.style.left = '0'; c.style.top = '0'; c.style.width = '100%'; c.style.height = '100%'; box.appendChild(c); });
    this.g = this.c1.getContext('2d'); this.f = this.c2.getContext('2d');
    this.c2.setAttribute('role', 'img'); this.c2.setAttribute('aria-label', 'Map of the site. Use the breadcrumb and the list under it to move.');
    this.hits = []; this.marks = []; this.cam = null; this.anim = null; this.dirty = true;
    this.theme();
    this.c2.addEventListener('click', function (e) { var h = self.hit(e); if (h) self.go(h); });
    this.c2.addEventListener('mousemove', function (e) { self.c2.style.cursor = self.hit(e) ? 'pointer' : 'default'; });
    window.addEventListener('resize', function () { self.resize(); });
    if (window.matchMedia) { var mq = window.matchMedia('(prefers-color-scheme: dark)'); if (mq.addEventListener) mq.addEventListener('change', function () { self.theme(); }); }
    this.resize();
    requestAnimationFrame(function loop(t) { if (self.c1.isConnected) self.frame(t); requestAnimationFrame(loop); });
  }
  var S = SiteMap.prototype;
  S.theme = function () {
    var cs = getComputedStyle(this.box), v = function (n) { return cs.getPropertyValue(n).trim(); };
    var c = this.col = {};
    ['bg', 'surface', 'raised', 'text', 'text-2', 'text-3', 'line', 'line-strong', 'primary', 'slab', 'office', 'side', 'side2', 'wall', 'mtop', 'mfront', 'mside', 'grid', 'link', 'ok', 'warn', 'crit', 'unk', 'ack', 'off', 'none', 'on-state'].forEach(function (n) { c[n] = v('--' + n); });
    this.dirty = true;
  };
  S.resize = function () {
    var r = this.box.getBoundingClientRect(), d = window.devicePixelRatio || 1, self = this;
    if (!r.width || !r.height) return;
    this.W = r.width; this.H = r.height; this.dpr = d;
    [this.c1, this.c2].forEach(function (c) { c.width = Math.round(self.W * d); c.height = Math.round(self.H * d); });
    this.cam = this.view(this.path); this.anim = null; this.dirty = true;
  };
  S.setInsets = function (i, dur) { this.insets = i; this.go(this.path, dur === undefined ? 900 : dur, true); };
  S.kind = function (p) {
    if (p.length === 0) return 'site'; if (p.length === 1) return 'building'; if (p.length === 2) return 'floor'; if (p.length === 3) return 'room';
    if (M.rack(p[3])) return p.length === 4 ? 'rack' : (p.length === 5 ? 'device' : 'vm');
    return 'device';
  };
  /* the camera that shows a path */
  S.view = function (p) {
    var k = this.kind(p), yaw = 30, pitch = 24, box, fill = .95, open = 0, fl = {}, rk = {};
    var L = M.LIFT, span = function (list) { var q = [1e9, 1e9, 1e9, -1e9, -1e9, -1e9]; list.forEach(function (f) { q = [Math.min(q[0], f.x0), Math.min(q[1], f.y0), Math.min(q[2], f.z), Math.max(q[3], f.x0 + f.w), Math.max(q[4], f.y0 + f.d), Math.max(q[5], f.z)]; }); return list.length ? q : [0, 0, 0, 40, 20, 0]; };
    var padl = (k === 'site' || k === 'building') ? this.min * 4.6 : 0;
    var rw = this.W - this.insets.l - this.insets.r - padl, rh = this.H - this.insets.t - this.insets.b;
    var tall = rw < rh * .9;
    M.floors.forEach(function (f) {
      var a = 1;
      if (k === 'building') a = f.b === p[0] ? 1 : .1;
      else if (k !== 'site') a = f.f === p[1] ? 1 : 0;
      if (p.length > 3) a = M.rack(p[3]) ? 0 : a;
      fl[f.key] = a;
    });
    M.racks.forEach(function (r) {
      var a = fl[r.f];
      if (p.length > 3 && M.rack(p[3])) a = r.id === p[3] ? 1 : (r.f === p[1] ? (p.length === 4 ? .6 : .2) : 0);
      rk[r.id] = a;
    });
    if ((k === 'site' || k === 'building') && rw < rh * 1.35) { pitch = 34; yaw = 26; }
    var q = span(k === 'site' ? M.floors : M.floors.filter(function (f) { return f.b === p[0]; }));
    M.racks.concat(M.devices.filter(function (d) { return d.x != null && d.f; })).forEach(function (r) { if (!M.floors.some(function (f) { return f.key === r.f && (k === 'site' || f.b === p[0]); })) return; q[0] = Math.min(q[0], r.x - .5); q[1] = Math.min(q[1], r.y - .5); q[3] = Math.max(q[3], r.x + 1.5); q[4] = Math.max(q[4], r.y + 1.5); });
    if (k === 'site') box = [q[0] - 1, q[1], q[2] - 1, q[3] + 1, q[4], q[5] + 3];
    else if (k === 'building') box = [q[0] - 2, q[1], q[2] - 1, q[3] + 2, q[4], q[5] + 5];
    else {
      var fo = M.floorOf(p[0], p[1]), z = fo.z;
      if (k === 'floor') { yaw = 0; pitch = 90; box = [fo.x0 - 1, fo.y0 - 1, z, fo.x0 + fo.w + 1, fo.y0 + fo.d + 1, z]; if (tall) { yaw = 0; } }
      else if (k === 'room') {
        var r = M.roomOf(p[0], p[1], p[2]), inRoom = M.racks.filter(function (q) { return q.f === p[1] && q.room === p[2]; }), hasRack = inRoom.length > 0;
        if (hasRack) { yaw = 14; pitch = 22; box = [1e9, 1e9, z, -1e9, -1e9, z]; inRoom.forEach(function (q) { box = [Math.min(box[0], q.x), Math.min(box[1], q.y), z, Math.max(box[3], q.x + RW), Math.max(box[4], q.y + RD), Math.max(box[5], z + high(q) * RK + 1)]; }); var mw = Math.max(0, 12 - (box[3] - box[0])) / 2; box[0] -= mw; box[3] += mw; }
        else { yaw = 0; pitch = 90; box = [r.x - 2, r.y - 2, z, r.x + r.w + 2, r.y + r.d + 2, z]; }
      } else {
        var rack = M.rack(p[3]);
        if (rack) {
          yaw = 0; pitch = 0;
          var HH = high(rack), RH = HH * RK, rx = rack.x, ry = rack.y, vz = function (v) { return z + (HH - v) * RK; };
          if (k === 'rack' || M.byId[p[4]].at !== 'front') { box = [rx - .1, ry, z, rx + RW + .1, ry, z + RH + .9]; fill = .98; }
          else {
            var d = M.byId[p[4]], top = vz(unitTop(d.u, d.h, d.of)), bot = vz(unitTop(d.u, d.h, d.of) + d.h * 50);
            if (d.virt) { open = 1; var deep = tall ? 5.4 : 2.5; box = [rx + .18, ry, bot - deep, rx + RW - .12, ry, top + .2]; }
            else { var m = Math.max(1.1, (top - bot)), lift = Math.max(0, (z - .25) - (bot - m)); box = [rx + .18, ry, bot - m + lift, rx + RW - .12, ry, top + m + lift]; }
          }
        } else {
          var dv = M.byId[p[3]]; yaw = 0; pitch = 90; var hw = 21, hd = 13, mid = function (v, a, b) { return a > b ? (a + b) / 2 : Math.min(Math.max(v, a), b); }, mx = mid(dv.x, fo.x0 + hw - 2, fo.x0 + fo.w + 2 - hw), my = mid(dv.y, fo.y0 + hd - 2, fo.y0 + fo.d + 2 - hd);
          box = [mx - hw, my - hd, z, mx + hw, my + hd, z];
        }
      }
    }
    var c = { yaw: yaw * Math.PI / 180, pitch: pitch * Math.PI / 180, cx: (box[0] + box[3]) / 2, cy: (box[1] + box[4]) / 2, cz: (box[2] + box[5]) / 2, s: 1, ox: this.insets.l + padl + rw / 2, oy: this.insets.t + rh / 2, open: open, fl: fl, rk: rk };
    var hx = .01, hy = .01, cos = Math.cos(c.yaw), sin = Math.sin(c.yaw);
    for (var i = 0; i < 8; i++) {
      var dx = box[i & 1 ? 3 : 0] - c.cx, dy = box[i & 2 ? 4 : 1] - c.cy, dz = box[i & 4 ? 5 : 2] - c.cz;
      hx = Math.max(hx, Math.abs(dx * cos + dy * sin)); hy = Math.max(hy, Math.abs(dz * Math.cos(c.pitch) + (-dx * sin + dy * cos) * Math.sin(c.pitch)));
    }
    c.s = Math.min(rw / (2 * hx), rh / (2 * hy)) * fill;
    return c;
  };
  /* the plan has changed under the map */
  S.reload = function () { var p = M.valid(this.path); this.cam = null; this.lastHost = null; this.go(p, 0); };
  S.go = function (path, dur, quiet) {
    if (dur === undefined) dur = 900;
    this.path = path.slice();
    var to = this.view(this.path);
    if (!this.cam || !dur || still.matches) { this.cam = to; this.anim = null; }
    else this.anim = { from: this.cam, to: to, t0: null, dur: dur };
    this.dirty = true;
    if (!quiet) this.onNav(this.path);
  };
  S.step = function (t) {
    var a = this.anim; if (a.t0 === null) a.t0 = t - 8;
    var x = Math.min(1, (t - a.t0) / a.dur), e = x < .5 ? 4 * x * x * x : 1 - Math.pow(-2 * x + 2, 3) / 2, A = a.from, B = a.to;
    var l = function (p, q) { return p + (q - p) * e; };
    var s = Math.exp(l(Math.log(A.s), Math.log(B.s)));
    var w = Math.abs(A.s - B.s) < 1e-6 ? e : (1 / A.s - 1 / s) / (1 / A.s - 1 / B.s);
    var c = { s: s, yaw: l(A.yaw, B.yaw), pitch: l(A.pitch, B.pitch), ox: l(A.ox, B.ox), oy: l(A.oy, B.oy), open: B.open > A.open ? Math.max(0, e * 2 - 1) : Math.max(0, A.open * (1 - e * 2)) + (A.open && B.open ? 1 : 0), fl: {}, rk: {},
      cx: A.cx + (B.cx - A.cx) * w, cy: A.cy + (B.cy - A.cy) * w, cz: A.cz + (B.cz - A.cz) * w };
    c.open = Math.min(1, c.open);
    var k; for (k in B.fl) c.fl[k] = l(A.fl[k], B.fl[k]); for (k in B.rk) c.rk[k] = l(A.rk[k], B.rk[k]);
    this.cam = c; this.dirty = true;
    if (x >= 1) { this.cam = B; this.anim = null; }
  };
  S.P = function (x, y, z) {
    var c = this.cam, dx = x - c.cx, dy = y - c.cy, dz = z - c.cz;
    var xr = dx * this.cos + dy * this.sin, yr = -dx * this.sin + dy * this.cos;
    return [c.ox + xr * c.s, c.oy - (dz * this.cp + yr * this.sp) * c.s];
  };
  S.trig = function () { var c = this.cam; this.cos = Math.cos(c.yaw); this.sin = Math.sin(c.yaw); this.cp = Math.cos(c.pitch); this.sp = Math.sin(c.pitch); };
  function poly(g, pts, fill, stroke, lw) {
    g.beginPath(); g.moveTo(pts[0][0], pts[0][1]); for (var i = 1; i < pts.length; i++) g.lineTo(pts[i][0], pts[i][1]); g.closePath();
    if (fill) { g.fillStyle = fill; g.fill(); } if (stroke) { g.strokeStyle = stroke; g.lineWidth = lw || 1; g.stroke(); }
  }
  S.rect3 = function (x0, y0, x1, y1, z) { return [this.P(x0, y0, z), this.P(x1, y0, z), this.P(x1, y1, z), this.P(x0, y1, z)]; };
  S.boxdraw = function (g, x0, y0, z, w, d, h, top, front, side, edge) {
    var P = this.P.bind(this);
    if (this.cp > .03) {
      poly(g, [P(x0, y0, z), P(x0 + w, y0, z), P(x0 + w, y0, z + h), P(x0, y0, z + h)], front, edge);
      if (this.sin > .03) poly(g, [P(x0 + w, y0, z), P(x0 + w, y0 + d, z), P(x0 + w, y0 + d, z + h), P(x0 + w, y0, z + h)], side, edge);
    }
    if (this.sp > .02) poly(g, this.rect3(x0, y0, x0 + w, y0 + d, z + h), top, edge);
  };
  S.seen = function (pts) {
    var x0 = 1e9, y0 = 1e9, x1 = -1e9, y1 = -1e9;
    pts.forEach(function (p) { x0 = Math.min(x0, p[0]); y0 = Math.min(y0, p[1]); x1 = Math.max(x1, p[0]); y1 = Math.max(y1, p[1]); });
    return x1 > 0 && y1 > 0 && x0 < this.W && y0 < this.H;
  };
  S.worstFloor = function (b, f) {
    var n = { crit: 0, warn: 0, ack: 0 };
    M.alarms && M.shown().forEach(function (a) { if (M.path(a.target)[1] === f) n[M.acked[a.key] ? 'ack' : a.sev]++; });
    return n.crit ? 'crit' : (n.warn ? 'warn' : (n.ack ? 'ack' : 'ok'));
  };
  /* core switch to the switch of every floor: one riser per building beside its racks, a duct under the lowest floor between buildings */
  S.links = function () {
    if (!M.core) return [];
    var riser = function (b) { var r = M.racks.filter(function (q) { return q.b === b.id; })[0], f = b.floors[0]; return { x: r ? r.x - 2 : b.x + b.w * .8, y: r ? r.y + RD + 3 : b.y + b.d * .3, low: f ? f.z + .2 : .2 }; };
    var cf = M.floorOf(M.core.b, M.core.f), o = riser(M.building(M.core.b)), from = M.core.rack ? M.rack(M.core.rack) : M.core, core = [from.x + 1.6, o.y, cf.z + .2];
    return M.feeds.map(function (e) {
      var f = M.floorOf(e.b, e.f), b = M.building(e.b), n = riser(b), p = [core, [o.x, o.y, cf.z + .2]];
      if (e.b !== M.core.b) p.push([o.x, o.y, o.low], [n.x, n.y, n.low]);
      p.push([n.x, n.y, f.z + .2], [Math.max(b.x + 1, n.x - b.w * .375), n.y, f.z + .2]);
      return { b: e.b, f: e.f, sw: e.sw, p: p };
    });
  };

  S.drawStatic = function () {
    var g = this.g, c = this.cam, col = this.col, self = this, min = this.min, u = this.u, P = this.P.bind(this);
    g.setTransform(this.dpr, 0, 0, this.dpr, 0, 0); g.globalAlpha = 1;
    g.fillStyle = col.bg; g.fillRect(0, 0, this.W, this.H);
    this.trig(); this.hits = [];
    var k = this.kind(this.path);
    var ground = 0; M.floors.forEach(function (f) { ground = Math.max(ground, c.fl[f.key]); });
    if (this.sp > .05 && ground > .05) {
      g.globalAlpha = ground; g.strokeStyle = col.grid; g.lineWidth = 1; g.beginPath();
      var i, a, b;
      var X0 = 1e9, X1 = -1e9, Y0 = 1e9, Y1 = -1e9, Z = 1e9; M.floors.forEach(function (f) { X0 = Math.min(X0, f.x0); X1 = Math.max(X1, f.x0 + f.w); Y0 = Math.min(Y0, f.y0); Y1 = Math.max(Y1, f.y0 + f.d); Z = Math.min(Z, f.z); });
      X0 -= 40; X1 += 40; Y0 -= 24; Y1 += 24; Z -= 1.2;
      for (i = X0; i <= X1; i += 8) { a = P(i, Y0, Z); b = P(i, Y1, Z); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); }
      for (i = Y0; i <= Y1; i += 8) { a = P(X0, i, Z); b = P(X1, i, Z); g.moveTo(a[0], a[1]); g.lineTo(b[0], b[1]); }
      g.stroke();
    }
    var links = this.links();
    M.floors.forEach(function (f) {
      var a = c.fl[f.key];
      var racksHere = M.racks.filter(function (r) { return r.f === f.f; }).sort(function (m, n) { return (n.y - m.y) || (m.x - n.x); });
      if (a > .01) self.drawFloor(f, a, links);
      racksHere.forEach(function (r) { if (c.rk[r.id] > .01) self.drawRack(f, r, c.rk[r.id]); });
    });
    g.globalAlpha = 1;
    if (k === 'site' || k === 'building') this.drawTags();
    if (c.open > .01) this.drawChassis();
    this.selected();
  };

  S.flat = function (pts, z) { var self = this; return pts.map(function (p) { return self.P(p[0], p[1], z); }); };
  /* upright sides of a shape that face the camera */
  S.sides = function (g, pts, z0, z1, front, side, edge, back) {
    var P = this.P.bind(this), i, n = pts.length, area = 0, p, q, list = [];
    for (i = 0; i < n; i++) { p = pts[i]; q = pts[(i + 1) % n]; area += p[0] * q[1] - q[0] * p[1]; }
    for (i = 0; i < n; i++) {
      p = pts[i]; q = pts[(i + 1) % n]; if (area < 0) { var s = p; p = q; q = s; }
      var nx = q[1] - p[1], ny = p[0] - q[0], see = -nx * this.sin + ny * this.cos; /* depth of the outward side */
      if (back ? see > 1e-4 : see < -1e-4) list.push([((p[0] + q[0]) * -this.sin + (p[1] + q[1]) * this.cos), p, q, Math.abs(nx) > Math.abs(ny)]);
    }
    list.sort(function (a, b) { return b[0] - a[0]; }).forEach(function (e) { poly(g, [P(e[1][0], e[1][1], z0), P(e[2][0], e[2][1], z0), P(e[2][0], e[2][1], z1), P(e[1][0], e[1][1], z1)], e[3] ? side : front, edge); });
  };
  S.picture = function (f) {
    var q = f.picture, self = this; if (!q || !q.src) return;
    this.pics = this.pics || {}; var im = this.pics[q.src];
    if (!im) { im = this.pics[q.src] = new Image(); im.onload = function () { self.dirty = true; }; im.src = q.src; return; }
    if (!im.complete || !im.naturalWidth) return;
    var g = this.g, d = this.dpr, x = f.x0 + q.x, y = f.y0 + q.y, o = this.P(x, y + q.d, f.z), ex = this.P(x + q.w, y + q.d, f.z), ey = this.P(x, y, f.z), w = im.naturalWidth, h = im.naturalHeight, was = g.globalAlpha;
    g.save(); g.globalAlpha = was * (q.opacity === undefined ? .6 : q.opacity);
    g.setTransform((ex[0] - o[0]) / w * d, (ex[1] - o[1]) / w * d, (ey[0] - o[0]) / h * d, (ey[1] - o[1]) / h * d, o[0] * d, o[1] * d); g.drawImage(im, 0, 0); g.restore();
  };
  S.thing = function (g, t, z) {
    var col = this.col, self = this, min = this.min, cx = t.x + t.w / 2, cy = t.y + t.d / 2, r = (t.turn || 0) * Math.PI / 180, co = Math.cos(r), si = Math.sin(r);
    var H = { machine: 1.2, line: .45, shelf: 2.2, desk: .75, wall: 1.5, door: .1, stairs: .3, lift: 2.2 }[t.kind], h = Math.min(t.h > 0 ? t.h : (H || .5), 3);
    var at = function (x, y) { return [cx + x * co - y * si, cy + x * si + y * co]; };
    var pts = [at(-t.w / 2, -t.d / 2), at(t.w / 2, -t.d / 2), at(t.w / 2, t.d / 2), at(-t.w / 2, t.d / 2)];
    if (t.kind === 'label') { var c0 = this.P(cx, cy, z); if (this.sp > .9 && t.text) T(g, t.text, c0[0], c0[1], Math.max(min, this.cam.s * .9), { a: 'center', w: 800, c: col['text-2'] }); return; }
    if (this.cp > .03) this.sides(g, pts, z, z + h, col.mfront, col.mside, col.wall);
    if (this.sp <= .02) return;
    poly(g, this.flat(pts, z + h), t.kind === 'wall' ? col.wall : col.mtop, col.wall);
    g.strokeStyle = col.wall; g.lineWidth = 1; g.beginPath();
    var ln = function (a, b) { var p = self.P(a[0], a[1], z + h), q = self.P(b[0], b[1], z + h); g.moveTo(p[0], p[1]); g.lineTo(q[0], q[1]); }, i, n;
    if (t.kind === 'stairs') for (n = Math.max(2, Math.round(t.w / .6)), i = 1; i < n; i++) ln(at(-t.w / 2 + t.w * i / n, -t.d / 2), at(-t.w / 2 + t.w * i / n, t.d / 2));
    if (t.kind === 'lift') { ln(pts[0], pts[2]); ln(pts[1], pts[3]); }
    g.stroke();
    if (t.text && this.sp > .9) { var c1 = this.P(cx, cy, z + h), w = t.w * this.cam.s; if (width(g, t.text, min, 600) < w - 4 && t.d * this.cam.s > min * 1.3) T(g, t.text, c1[0], c1[1], min, { a: 'center', w: 600, c: col['text-2'] }); }
  };

  S.drawFloor = function (f, a, links) {
    var g = this.g, col = this.col, self = this, P = this.P.bind(this), z = f.z, u = this.u, min = this.min, c = this.cam;
    var worst = this.worstFloor(f.b, f.f);
    g.globalAlpha = a;
    var top = this.flat(f.outline, z);
    if (!this.seen(top.concat([P(f.x0, f.y0, z + 12)]))) return;
    if (this.cp > .03) this.sides(g, f.outline, z - .9, z, col.side, col.side2, col.line);
    g.globalAlpha = a * (this.kind(this.path) === 'site' ? .93 : 1);
    poly(g, top, col.slab);
    g.globalAlpha = a;
    var i, p, q;
    f.rooms.forEach(function (r) { if (r.zone === 'office') poly(g, self.flat(r.pts, z), col.office); });
    this.picture(f);
    g.save(); g.beginPath(); top.forEach(function (t, n) { if (n) g.lineTo(t[0], t[1]); else g.moveTo(t[0], t[1]); }); g.closePath(); g.clip();
    g.strokeStyle = col.grid; g.lineWidth = 1; g.beginPath();
    for (i = 8; i < f.w; i += 8) { p = P(f.x0 + i, f.y0, z); q = P(f.x0 + i, f.y0 + f.d, z); g.moveTo(p[0], p[1]); g.lineTo(q[0], q[1]); }
    for (i = 8; i < f.d; i += 8) { p = P(f.x0, f.y0 + i, z); q = P(f.x0 + f.w, f.y0 + i, z); g.moveTo(p[0], p[1]); g.lineTo(q[0], q[1]); }
    g.stroke(); g.restore();
    poly(g, top, null, worst === 'ok' ? col['line-strong'] : col[worst], worst === 'ok' ? 1 : 2.5 * u);
    this.hits.push({ poly: top, go: this.path.length === 0 ? [f.b] : [f.b, f.f], a: a });
    var wall = this.cp > .25 ? 1.5 : 0;
    var rooms = f.rooms.slice().sort(function (m, n) { return (n.y - m.y) || (m.x - n.x); });
    rooms.forEach(function (r) {
      var q0 = self.flat(r.pts, z);
      poly(g, q0, null, col.wall, r.zone === 'office' ? 1.2 : .7);
      if (r.zone === 'office' && wall && r.kind !== 'corridor') {
        g.globalAlpha = a * .5;
        self.sides(g, r.pts, z, z + wall, col.mfront, col.mside, col.wall, true); /* only the walls behind, so the room stays open */
        g.globalAlpha = a;
      }
      var pp = self.path, sel = pp.length === 4 && !M.rack(pp[3]) && pp[1] === f.f && pp[2] === r.id;
      if (sel) { var st = M.state(pp[3]); g.globalAlpha = a * .16; poly(g, q0, col[st] || col.ok); g.globalAlpha = a; poly(g, q0, null, col[st] || col.ok, 2.5 * u); }
      if (self.path.length >= 2 && a > .9) self.hits.push({ poly: q0, go: [f.b, f.f, r.id], a: a });
    });
    f.things.slice().sort(function (m, n) { return (n.y - m.y) || (m.x - n.x); }).forEach(function (t) { self.thing(g, t, z); });
    links.forEach(function (ln) {
      if (ln.f !== f.f) return;
      var bw = M.state(ln.sw), bad = bw === 'crit' || bw === 'unk';
      g.strokeStyle = bad ? col.crit : col.link; g.lineWidth = (bad ? 2.5 : 1.2) * u; g.setLineDash(bad ? [6 * u, 5 * u] : []); g.beginPath();
      ln.p.forEach(function (pt, n) { var s = P(pt[0], pt[1], pt[2]); if (n) g.lineTo(s[0], s[1]); else g.moveTo(s[0], s[1]); }); g.stroke(); g.setLineDash([]);
    });
    /* room names */
    if (this.sp > .9 && a > .6) f.rooms.forEach(function (r) {
      var q0 = P(r.x, r.y + r.d, z), w = r.w * c.s, h = r.d * c.s, fs = Math.max(min, Math.min(min * 1.5, c.s * .9));
      var name = r.name.toUpperCase();
      if (r.free) { var mid = [0, 0]; r.pts.forEach(function (e) { mid[0] += e[0] / r.pts.length; mid[1] += e[1] / r.pts.length; }); var pm = P(mid[0], mid[1], z); if (width(g, name, fs, 800) < w - fs) T(g, name, pm[0], pm[1], fs, { a: 'center', w: 800, c: col['text-3'] }); return; }
      if (width(g, name, fs, 800) < w - fs && h > fs * 1.6) T(g, name, q0[0] + fs * .45, q0[1] + fs * .85, fs, { w: 800, c: col['text-3'] });
    });
    g.globalAlpha = 1;
  };

  S.boost = function () { var x = Math.max(0, Math.min(1, (16 - this.cam.s) / 8)); return { w: 1 + .34 * x, h: 1 + .3 * x }; };
  S.drawRack = function (f, r, a) {
    var HH = high(r), bo = this.boost(), RW = bo.w * 3.2, RH = bo.h * HH * RK;
    var g = this.g, col = this.col, P = this.P.bind(this), x = f.x + r.x, y = r.y, z = f.z, c = this.cam, min = this.min, u = this.u;
    var tl = P(x, y, z + RH), tr = P(x + RW, y, z + RH), bl = P(x, y, z);
    if (!this.seen([tl, tr, bl, P(x + RW, y + RD, z)])) return;
    g.globalAlpha = a;
    var flat = this.cp > .995 && this.sin < .03;
    var wide = .25 * c.s < 6;
    if (this.sin > .03 && this.cp > .03) poly(g, [P(x + RW, y, z), P(x + RW, y + RD, z), P(x + RW, y + RD, z + RH), P(x + RW, y, z + RH)], wide ? '#4a515b' : '#17191c', '#8b9199');
    var uPx = .25 * c.s * this.cp;
    if (this.cp > .06) {
      var d = this.dpr, ex = (tr[0] - tl[0]) / HW, ey = (tr[1] - tl[1]) / HW, fx = (bl[0] - tl[0]) / HH, fy = (bl[1] - tl[1]) / HH;
      g.save(); g.setTransform(ex * d, ey * d, fx * d, fy * d, tl[0] * d, tl[1] * d);
      drawFront(g, r, uPx, function (id) { return M.state(id); });
      g.restore();
      poly(g, [tl, tr, P(x + RW, y, z), bl], null, wide ? '#dfe3e8' : '#6b7079', wide ? 1.6 * u : Math.max(1, u));
    }
    if (this.sp > .05) {
      var top = this.rect3(x, y, x + RW, y + RD, z + RH);
      poly(g, top, wide ? '#6b737f' : '#2b2f35', wide ? '#dfe3e8' : '#8b9199', 1);
      if (this.sp > .9 && RW * c.s > min * 1.2) {
        var m = P(x + RW / 2, y + RD / 2, z + RH);
        T(g, r.name.replace(/^rack\s+/i, '').slice(0, 3), m[0], m[1], Math.max(min, Math.min(min * 1.8, c.s * 1.4)), { a: 'center', w: 800, c: '#fff' });
      }
    }
    var face = this.cp > .06 ? [tl, tr, P(x + RW, y, z), bl] : this.rect3(x, y, x + RW, y + RD, z + RH);
    if (a > .5) this.hits.push({ poly: face, go: [r.b, r.f, r.room, r.id], a: a });
    if (flat) g.globalAlpha = 1;
    if (this.sp < .02 && this.cp > .99) {
      var at = function (lu, lv) { return [tl[0] + (tr[0] - tl[0]) * lu / HW, tl[1] + (bl[1] - tl[1]) * lv / HH]; };
      rackText(g, r, at, uPx, min, function (id) { return M.state(id); });
      var wpx = tr[0] - tl[0];
      if (this.path.length === 4) {
        var fs = Math.max(min, Math.min(min * 1.4, wpx / 20));
        var label = r.name + ' · ' + r.size + ' U' + (r.kw === null ? '' : ' · ' + r.kw + ' kW') + (r.temp === null ? '' : ' · ' + r.temp + ' °C');
        if (width(g, label, fs, 800) > wpx) label = r.name;
        T(g, label, tl[0], tl[1] - fs * .9, fs, { w: 800, c: col.text });
      }
      var self = this;
      if (a > .9) r.units.forEach(function (n) {
        if (!n.id) return;
        var q = [at(60, unitTop(n.u, n.h, n.of)), at(600, unitTop(n.u, n.h, n.of)), at(600, unitTop(n.u, n.h, n.of) + n.h * 50), at(60, unitTop(n.u, n.h, n.of) + n.h * 50)];
        self.hits.push({ poly: q, go: [r.b, r.f, r.room, r.id, n.id], a: 1 });
      });
    }
    g.globalAlpha = 1;
  };

  /* building and floor names around the site */
  S.drawTags = function () {
    var g = this.g, col = this.col, self = this, min = this.min, u = this.u, c = this.cam;
    var taken = this.tagBoxes = [];
    M.buildings.forEach(function (b) {
      if (!b.floors.length) return;
      var last = b.floors[b.floors.length - 1], a = c.fl[last.key]; if (a < .4) return;
      g.globalAlpha = a;
      var p = self.P(b.x, b.y + b.d, last.z), fs = self.W < 560 ? min : min * 1.5, name = b.name.toUpperCase();
      var ny = p[1] - fs * 1.25, nw = width(g, name, fs, 800), bo = self.boost();
      M.racks.forEach(function (r) { if (r.f !== last.f) return; var t = self.P(r.x, r.y + RD, last.z + high(r) * RK * bo.h), t2 = self.P(r.x + RW * bo.w, r.y, last.z + high(r) * RK * bo.h); if (t[0] < p[0] + nw && t2[0] > p[0]) ny = Math.min(ny, t[1] - fs * 1.9); });
      ny = Math.max(ny, self.insets.t + fs);
      g.fillStyle = col.primary; g.fillRect(p[0], ny + fs * .75, fs * 2.2, Math.max(3, 4 * u));
      T(g, name, p[0], ny, fs, { w: 800, c: col.text });
      b.floors.forEach(function (f) {
        var q = self.P(b.x, b.y, f.z), st = self.worstFloor(b.id, f.f), t = f.short, w = width(g, t, min, 800) + min * (st === 'ok' ? .8 : 2);
        var x = q[0] - w - min * .4, y = q[1] - min * .9;
        g.fillStyle = st === 'ok' ? col.surface : col[st]; g.fillRect(x, y - min * .2, w, min * 1.5);
        g.strokeStyle = col['line-strong']; g.lineWidth = 1; g.strokeRect(x, y - min * .2, w, min * 1.5);
        T(g, t, x + min * .4, y + min * .55, min, { w: 800, c: st === 'ok' ? col.text : col['on-state'] });
        if (st !== 'ok') shape(g, st, x + w - min * .7, y + min * .55, min * .36, col['on-state'], col[st]);
        taken.push([x, y - min * .2, w, min * 1.5]);
        self.hits.push({ poly: [[x, y], [x + w, y], [x + w, y + min * 1.5], [x, y + min * 1.5]], go: [b.id, f.f], a: 1 });
      });
      /* office in front and shopfloor behind, named once on the top floor where the plan has both */
      var part = function (z) { var l = last.rooms.filter(function (r) { return z ? r.zone === 'office' : r.kind === 'shop'; }); return l.length ? [Math.min.apply(null, l.map(function (r) { return r.y; })), Math.max.apply(null, l.map(function (r) { return r.y + r.d; }))] : null; }, of = part(1), sf = part(0);
      if (self.W >= 560 && of && sf && of[1] <= sf[0] + 1) {
        var zs = last.z, o = self.P(b.x + b.w * .22, b.y, zs), s = self.P(b.x + b.w, sf[0] + (sf[1] - sf[0]) * .22, zs), ow = width(g, 'OFFICE', min * .9, 800), sw = width(g, 'SHOPFLOOR', min * .9, 800);
        s[0] = Math.min(s[0], self.W - self.insets.r - sw - min);
        T(g, 'OFFICE', o[0] - ow - min * .3, o[1] + min * 1.3, min * .9, { w: 800, c: col['text-2'] });
        T(g, 'SHOPFLOOR', s[0] + min * .6, s[1] + min * .2, min * .9, { w: 800, c: col['text-2'] });
        taken.push([o[0] - ow - min * .3, o[1] + min * .7, ow, min * 1.2], [s[0] + min * .6, s[1] - min * .4, sw, min * 1.2]);
      }
      g.globalAlpha = 1;
    });
  };

  S.slot = function () {
    var p = this.path, d = M.byId[p[4]], r = M.rack(p[3]), HH = high(r), x = r.x, z = M.floorOf(p[0], p[1]).z, t = unitTop(d.u, d.h, d.of);
    var a = this.P(x + 60 * RK, r.y, z + (HH - t) * RK), b = this.P(x + 600 * RK, r.y, z + (HH - t - d.h * 50) * RK);
    return { x: a[0], y: a[1], w: b[0] - a[0], h: b[1] - a[1] };
  };
  /* a host opens: its virtual machines as tiles inside the chassis */
  S.drawChassis = function () {
    var p = this.path.length > 4 ? this.path : this.lastHost; if (!p) return;
    var host = M.byId[p[4]]; if (!host || !host.virt || host.at !== 'front') return;
    this.lastHost = p;
    var g = this.g, col = this.col, min = this.min, u = this.u, o = this.cam.open, self = this;
    var keep = this.path; this.path = p; var s = this.slot(); this.path = keep;
    var list = M.vms.filter(function (v) { return v.host === host.id; });
    var pad = min * .6, free = this.W - this.insets.l - this.insets.r, w = Math.max(s.w, Math.min(free - pad * 2, min * 56)), x = Math.max(this.insets.l + pad, Math.min(s.x + s.w / 2 - w / 2, this.W - this.insets.r - w - pad)), y = s.y + s.h + min * .6, full = this.H - this.insets.b - y - pad * .5;
    var cols = w > min * 40 ? 3 : (w > min * 24 ? 2 : 1), rows = Math.ceil(list.length / cols);
    var h = Math.min(full, rows * min * 9.4 + pad * 3 + min * 1.6) * o;
    if (h < 4) return;
    g.save(); g.globalAlpha = Math.min(1, o * 1.5);
    g.beginPath(); g.rect(x - 4, y, w + 8, h + 4); g.clip();
    g.fillStyle = '#101215'; g.fillRect(x, y, w, h); g.strokeStyle = '#8b9199'; g.lineWidth = 2 * u; g.strokeRect(x, y, w, h);
    var fh = min * 1.6;
    T(g, host.name + ' · ' + host.virt + ' · ' + list.length + ' virtual machines', x + pad, y + pad * .6 + fh / 2, min, { w: 800, c: '#fff', max: w - pad * 2 });
    var th = (Math.min(full, rows * min * 9.4 + pad * 3 + fh) - fh - pad * 2) / rows, tw = (w - pad * (cols + 1)) / cols;
    list.forEach(function (v, i) {
      var tx = x + pad + (i % cols) * (tw + pad), ty = y + fh + pad + Math.floor(i / cols) * th, hh = th - pad * .7;
      var st = M.state(v.id), m = (window.LIVE.load || {})[v.id], sel = self.path[5] === v.id;
      g.fillStyle = '#1d2025'; g.fillRect(tx, ty, tw, hh);
      g.strokeStyle = calm(st) ? '#474d55' : col[st]; g.lineWidth = calm(st) ? 1 : 3 * u; g.strokeRect(tx, ty, tw, hh);
      if (sel) { g.strokeStyle = col.primary; g.lineWidth = 4 * u; g.strokeRect(tx - 4 * u, ty - 4 * u, tw + 8 * u, hh + 8 * u); }
      var stc = st === 'ok' ? '#7fd58a' : st === 'none' || st === 'off' ? '#9aa0a8' : (st === 'crit' ? '#ff8a80' : (st === 'warn' ? '#ffb74d' : '#9cc7ff'));
      shape(g, st, tx + min * .8, ty + min * .95, min * .38, stc, '#1d2025');
      var word = calm(st) ? '' : WORD[st], ww = word ? width(g, word, min, 800) + min * .6 : 0;
      T(g, v.name, tx + min * 1.6, ty + min, min * 1.1, { w: 800, c: '#fff', max: tw - min * 2 - ww });
      if (word) T(g, word, tx + tw - min * .5, ty + min, min, { w: 800, a: 'right', c: stc });
      var yy = ty + min * 2.35;
      if (hh > min * 5.6) { T(g, v.role, tx + min * .6, yy, min, { c: '#b9bfc7', max: tw - min }); yy += min * 1.35; }
      var bars = m ? [['CPU', m.cpu], ['Mem', m.mem], ['Disk', m.disk]] : [];
      if (!m) { if (v.address && hh > yy - ty + min * .4) T(g, v.address, tx + min * .6, yy, min, { c: '#b9bfc7', max: tw - min }); }
      else if (hh > yy - ty + min * 3.4) bars.forEach(function (b, n) {
        var by = yy + n * min * 1.22, bx = tx + min * 3, bw = tw - min * 6.8, hot = b[1] >= 90;
        T(g, b[0], tx + min * .6, by, min, { c: '#b9bfc7' });
        g.fillStyle = '#353a42'; g.fillRect(bx, by - min * .22, bw, min * .44); g.fillStyle = hot ? '#ff8a80' : '#d5d9de'; g.fillRect(bx, by - min * .22, bw * b[1] / 100, min * .44);
        T(g, b[1] + ' %', tx + tw - min * .5, by, min, { a: 'right', w: hot ? 800 : 500, c: hot ? '#ff8a80' : '#fff' });
      });
      else if (hh > yy - ty + min * .4) T(g, 'Disk ' + m.disk + ' %', tx + min * .6, yy, min, { c: m.disk >= 90 ? '#ff8a80' : '#b9bfc7', max: tw - min });
      if (o > .9) { var q = [[tx, ty], [tx + tw, ty], [tx + tw, ty + hh], [tx, ty + hh]]; self.hits.push({ poly: q, go: p.slice(0, 5).concat([v.id]), a: 1 }); if (!calm(st)) self.vmMarks.push({ q: q, st: st }); }
    });
    g.restore();
  };
  S.selected = function () {
    var p = this.path; if (p.length < 5 || !M.rack(p[3]) || M.byId[p[4]].at !== 'front') return;
    if (this.anim) return;
    var g = this.g, s = this.slot(); g.strokeStyle = this.col.primary; g.lineWidth = 4 * this.u; g.strokeRect(s.x - 5 * this.u, s.y - 3 * this.u, s.w + 10 * this.u, s.h + 6 * this.u);
  };

  function ring(g, x, y, r, col, alpha, lw) { g.globalAlpha = alpha; g.strokeStyle = col; g.lineWidth = lw; g.beginPath(); g.arc(x, y, r, 0, 7); g.stroke(); g.globalAlpha = 1; }
  S.pulse = function (x, y, r, st, t, a) {
    var g = this.f, col = this.col[st], u = this.u, k;
    if (st === 'none' || st === 'off') return;
    if (still.matches) { if (st !== 'ok') ring(g, x, y, r + 5 * u, col, a, (st === 'crit' ? 4 : 2.5) * u); return; }
    if (st === 'ok') { k = (t / 3600 + (x * .0013 + y * .0021)) % 1; ring(g, x, y, r + k * 5 * u, col, .3 * (1 - k) * a, u); }
    else if (st === 'warn') { k = (t / 2200) % 1; ring(g, x, y, r + k * 13 * u, col, .8 * (1 - k) * a, 2.5 * u); }
    else if (st === 'crit') { for (var i = 0; i < 2; i++) { k = (t / 1500 + i * .5) % 1; ring(g, x, y, r + k * 30 * u, col, (1 - k) * a, 3.5 * u); } }
    else ring(g, x, y, r + 4 * u, col, .8 * a, 1.5 * u);
  };

  S.drawFx = function (t) {
    var g = this.f, c = this.cam, col = this.col, self = this, u = this.u, min = this.min;
    g.setTransform(this.dpr, 0, 0, this.dpr, 0, 0); g.clearRect(0, 0, this.W, this.H); g.globalAlpha = 1;
    this.trig(); this.marks = [];
    var P = this.P.bind(this), k = this.kind(this.path), far = k === 'site' || k === 'building';
    /* data moving on the links */
    if (!still.matches && this.sp > .05) this.links().forEach(function (ln) {
      var a = c.fl[ln.f], lw = M.state(ln.sw); if (a < .3 || lw === 'crit' || lw === 'unk') return;
      var pts = ln.p.map(function (p) { return P(p[0], p[1], p[2]); }), len = [], total = 0, i;
      for (i = 1; i < pts.length; i++) { len.push(Math.hypot(pts[i][0] - pts[i - 1][0], pts[i][1] - pts[i - 1][1])); total += len[i - 1]; }
      var at = (t * .05 * u + M.floorOf(ln.b, ln.f).level * 40 + 400) % (90 * u);
      g.fillStyle = col.text; g.globalAlpha = .55 * a;
      for (; at < total; at += 90 * u) { var d = at; for (i = 0; i < len.length && d > len[i]; i++) d -= len[i]; if (i >= len.length) break; var q = d / (len[i] || 1); g.fillRect(pts[i][0] + (pts[i + 1][0] - pts[i][0]) * q - 1.5 * u, pts[i][1] + (pts[i + 1][1] - pts[i][1]) * q - 1.5 * u, 3 * u, 3 * u); }
      g.globalAlpha = 1;
    });
    var names = [];
    /* markers of the devices in the rooms; close ones that are fine become one counted box */
    M.floors.forEach(function (f) {
      var a = c.fl[f.key]; if (a < .3) return;
      var list = M.devices.filter(function (d) { return !d.rack && d.f === f.f; }).map(function (d) { var s = P(f.x + d.x, d.y, f.z + .1); return { d: d, x: s[0], y: s[1], st: M.state(d.id) }; });
      var chip = c.s > 14 && self.sp > .9, r = chip ? Math.min(Math.max(min * .75, c.s * .75), min * 1.5) : Math.min(6 * u, Math.max(3 * u, c.s * .45));
      var groups = [];
      list.forEach(function (m) {
        if (calm(m.st)) { for (var i = 0; i < groups.length; i++) if (Math.hypot(groups[i].x - m.x, groups[i].y - m.y) < r * 2.4) { groups[i].n.push(m); return; } }
        if (calm(m.st)) groups.push({ x: m.x, y: m.y, n: [m] });
      });
      list.filter(function (m) { return !calm(m.st); }).concat(groups.map(function (gr) { return gr.n.length > 1 ? { x: gr.x, y: gr.y, st: worst(gr.n.map(function (o) { return o.d.id; })), n: gr.n } : gr.n[0]; })).forEach(function (m) {
        if (m.x < -20 || m.y < -20 || m.x > self.W + 20 || m.y > self.H + 20) return;
        var st = m.st, rr = calm(st) ? r : r * (chip ? 1.1 : 1.6);
        g.globalAlpha = a;
        self.pulse(m.x, m.y, rr, st, t, a);
        g.globalAlpha = a;
        if (m.n) { g.fillStyle = col.surface; g.strokeStyle = col[st]; g.lineWidth = 2 * u; var w = Math.max(rr * 2, min * 1.8); g.fillRect(m.x - w / 2, m.y - min * .75, w, min * 1.5); g.strokeRect(m.x - w / 2, m.y - min * .75, w, min * 1.5); T(g, String(m.n.length), m.x, m.y, min, { a: 'center', w: 800, c: col.text }); }
        else if (chip) {
          g.fillStyle = col.surface; g.fillRect(m.x - rr, m.y - rr, rr * 2, rr * 2); g.strokeStyle = col[st]; g.lineWidth = (calm(st) ? 1.5 : 3) * u; g.strokeRect(m.x - rr, m.y - rr, rr * 2, rr * 2);
          glyph(g, m.d.type, m.x, m.y, rr * .72, col.text);
          shape(g, st, m.x + rr, m.y - rr, Math.max(4 * u, rr * .33), col[st], col.surface);
          names.push({ m: m, r: rr, a: a });
        } else shape(g, st, m.x, m.y, rr * .8, col[st], col.surface);
        g.globalAlpha = 1;
        var go = m.n ? [f.b, f.f] : M.path(m.d.id);
        if (self.path.length >= 2 || !calm(st)) self.marks.push({ x: m.x, y: m.y, r: Math.max(rr, 22), go: go });
      });
    });
    /* device names where there is room */
    var boxes = [];
    names.sort(function (a, b) { return RANK[b.m.st] - RANK[a.m.st]; }).forEach(function (n) {
      var m = n.m, w = width(g, m.d.name, min, 700) + min * .5, x = m.x - w / 2, y = m.y + n.r + min * .2, h = min * 1.25;
      if (c.s < 20 && calm(m.st)) return;
      if (boxes.some(function (b) { return x < b[0] + b[2] && x + w > b[0] && y < b[1] + b[3] && y + h > b[1]; })) return;
      boxes.push([x, y, w, h]); g.globalAlpha = n.a; g.fillStyle = m.st === 'ok' ? col.surface : col[m.st]; g.fillRect(x, y, w, h);
      T(g, m.d.name, m.x, y + h / 2, min, { a: 'center', w: 700, c: m.st === 'ok' ? col.text : col['on-state'] }); g.globalAlpha = 1;
    });
    /* one marker per rack in the wide views; outlines on the units in the rack views */
    var tags = []; /* rack names never lie on each other */
    M.racks.forEach(function (r) {
      var a = c.rk[r.id]; if (a < .3) return;
      var f = M.floorOf(r.b, r.f), HH = high(r), RH = HH * RK, x = r.x, low = worst(r.units.concat(r.side).filter(function (n) { return n.id; }).map(function (n) { return n.id; }));
      if (self.cp > .99 && self.sp < .02) {
        var tl = P(x, r.y, f.z + RH), br = P(x + RW, r.y, f.z), sx = (br[0] - tl[0]) / HW, sy = (br[1] - tl[1]) / HH;
        r.units.forEach(function (n) {
          if (!n.id) return; var st = M.state(n.id); if (calm(st)) return;
          var y = tl[1] + unitTop(n.u, n.h, n.of) * sy, h = n.h * 50 * sy, px = tl[0] + 60 * sx, w = 540 * sx;
          var beat = still.matches ? 1 : .5 + .5 * Math.sin(t / (st === 'crit' ? 210 : 380));
          g.globalAlpha = a * (st === 'unk' ? .45 : .12 + .22 * beat); g.fillStyle = st === 'unk' ? '#000' : col[st]; g.fillRect(px, y, w, h);
          g.globalAlpha = a; g.strokeStyle = col[st]; g.lineWidth = (st === 'crit' ? 4 : 3) * u; g.strokeRect(px, y, w, h);
          if (st === 'crit' && !still.matches) { var kk = (t / 1500) % 1, e = kk * 16 * u; g.globalAlpha = (1 - kk) * a; g.strokeRect(px - e, y - e, w + e * 2, h + e * 2); }
          g.globalAlpha = a; shape(g, st, px + w + min * .9, y + h / 2, min * .45, col[st], col.bg); g.globalAlpha = 1;
        });
      } else {
        var bo = self.boost(), p = P(x + RW * bo.w / 2, r.y + RD / 2, f.z + RH * bo.h), rr = Math.min(min * .6, Math.max(4 * u, c.s * .5));
        var py = p[1] - rr * 1.6;
        g.globalAlpha = a; self.pulse(p[0], py, rr, low, t, a); g.globalAlpha = a; shape(g, low, p[0], py, rr, col[low], col.surface); g.globalAlpha = 1;
        self.marks.push({ x: p[0], y: py, r: 22, go: [r.b, r.f, r.room, r.id] });
        if (self.path.length >= 2) { var tw = width(g, r.name, min, 800), ty = py - rr - min * 1.7, lies = function () { return tags.some(function (q) { return Math.abs(q[0] - p[0]) < (q[2] + tw) / 2 + 10 && Math.abs(q[1] - ty) < min * 1.4; }); }; while (lies() && ty > 0) ty -= min * 1.5; tags.push([p[0], ty, tw]); g.fillStyle = col.surface; g.fillRect(p[0] - tw / 2 - 4, ty, tw + 8, min * 1.3); T(g, r.name, p[0], ty + min * .65, min, { a: 'center', w: 800, c: col.text }); }
      }
    });
    this.plates = [];
    if (far && this.W >= 560) M.racks.forEach(function (r, i) {
      var a = c.fl[r.f]; if (a < .5 || (i && M.racks[i - 1].f === r.f)) return;
      var f = M.floorOf(r.b, r.f), n = M.racks.filter(function (q) { return q.f === r.f; }).length;
      var bo = self.boost(), p = P(f.x + r.x + n * 2.3 * bo.w + 2, r.y, f.z + 6), text = n + (n > 1 ? ' racks' : ' rack'), w = width(g, text, min, 800) + min;
      g.globalAlpha = a; g.strokeStyle = col.text; g.lineWidth = u; g.beginPath(); g.moveTo(p[0] - min * .8, p[1]); g.lineTo(p[0] + min * .3, p[1]); g.stroke();
      g.fillStyle = col.text; g.fillRect(p[0] + min * .3, p[1] - min * .8, w, min * 1.6); T(g, text, p[0] + min * .8, p[1], min, { w: 800, c: col.bg }); g.globalAlpha = 1;
      self.plates.push([p[0] - min * .8, p[1] - min * .8, w + min * 1.1, min * 1.6]);
      self.marks.push({ x: p[0] + min * .3 + w / 2, y: p[1], r: w / 2, h: min, go: [r.b, r.f, r.room] });
    });
    (this.vmMarks || []).forEach(function (v) {
      if (self.cam.open < .9) return;
      var q = v.q, x = q[0][0], y = q[0][1], w = q[1][0] - x, h = q[2][1] - y, kk = still.matches ? 0 : (t / 1500) % 1, e = kk * 14 * u;
      g.globalAlpha = 1 - kk; g.strokeStyle = col[v.st]; g.lineWidth = 3 * u; g.strokeRect(x - e, y - e, w + 2 * e, h + 2 * e); g.globalAlpha = 1;
    });
    if (far) this.beacons(t);
  };
  S.spot = function (a) {
    var d = M.byId[a.target] || M.rack(a.target) || M.byId[M.vmById[a.target].host], f = M.floorOf(d.b, d.f);
    if (d.rack) { var r = M.rack(d.rack); return { d: d, p: this.P(r.x + RW / 2, r.y, f.z + (high(r) - (d.at === 'front' ? unitTop(d.u, d.h, d.of) : high(r) / 2)) * RK) }; }
    return { d: d, p: this.P(f.x + d.x, d.y, f.z + .1) };
  };
  /* a flag on a pole over every open alarm, so the place is seen from across the room */
  S.beacons = function (t) {
    var g = this.f, col = this.col, self = this, min = this.min, u = this.u, placed = (this.tagBoxes || []).slice();
    var list = M.shown().map(function (a) { var s = self.spot(a); return { a: a, p: s.p, d: s.d }; }).sort(function (a, b) { return a.p[1] - b.p[1]; });
    var PP = this.P.bind(this), bo = this.boost();
    M.racks.forEach(function (r) {
      var f = M.floorOf(r.b, r.f); if (self.cam.fl[f.key] < .5) return;
      var a = PP(f.x + r.x, r.y, f.z + high(r) * RK * bo.h), b = PP(f.x + r.x + RW * bo.w, r.y, f.z);
      placed.push([a[0], a[1] - min, b[0] - a[0], b[1] - a[1] + min]);
    });
    (this.plates || []).forEach(function (q) { placed.push(q); });
    list.forEach(function (it) {
      if (self.cam.fl[it.d.f] < .3) return;
      var st = M.acked[it.a.key] ? 'ack' : it.a.sev;
      if (self.W < 560) { /* a phone: shapes only, the list below names them */
        self.pulse(it.p[0], it.p[1], 8 * u, st, t, 1); shape(g, st, it.p[0], it.p[1], 8 * u, col[st], col.surface);
        self.marks.push({ x: it.p[0], y: it.p[1], r: 22, go: M.path(it.a.target) }); return;
      }
      var fs = min * 1.15, label = it.a.short, w = width(g, label, fs, 800) + fs * 2.2, h = fs * 1.8;
      var px = it.p[0], py = it.p[1], x, y, i, c;
      var spots = [[-w / 2, -h - min * 2.6], [min * 2, -h - min * 1.6], [-w - min * 2, -h - min * 1.6], [min * 3, -h / 2], [-w - min * 3, -h / 2], [-w / 2, min * 2], [min * 2, min * 1.4], [-w - min * 2, min * 1.4], [-w / 2, -h - min * 5.5], [-w / 2, min * 4.6], [min * 7, -h - min * 3], [-w - min * 7, -h - min * 3], [min * 8, min * 2], [-w - min * 8, min * 2], [-w / 2, -h - min * 9]];
      var hit = function () { return placed.some(function (b) { return x < b[0] + b[2] + 4 && x + w + 4 > b[0] && y < b[1] + b[3] + 4 && y + h + 4 > b[1]; }); };
      for (i = 0; i < spots.length; i++) {
        c = spots[i]; x = Math.min(Math.max(px + c[0], self.insets.l + 4), self.W - self.insets.r - w - 4); y = Math.min(Math.max(py + c[1], self.insets.t + 2), self.H - self.insets.b - h - 2);
        if (!hit()) break;
      }
      placed.push([x, y, w, h]);
      self.pulse(it.p[0], it.p[1], 7 * u, st === 'ack' ? 'ack' : st, t, 1);
      shape(g, st, it.p[0], it.p[1], 6 * u, col[st], col.surface);
      g.strokeStyle = col[st]; g.lineWidth = 2.5 * u; g.beginPath(); g.moveTo(px, py); g.lineTo(Math.min(Math.max(px, x + 8), x + w - 8), Math.min(Math.max(py, y), y + h)); g.stroke();
      g.fillStyle = col[st]; g.fillRect(x, y, w, h);
      shape(g, st, x + fs * .85, y + h / 2, fs * .42, col['on-state'], col[st]);
      T(g, label, x + fs * 1.65, y + h / 2, fs, { w: 800, c: col['on-state'] });
      self.marks.push({ x: x + w / 2, y: y + h / 2, r: w / 2, h: h / 2, go: M.path(it.a.target) });
    });
  };
  function inside(p, x, y) { var i, j, c = false; for (i = 0, j = p.length - 1; i < p.length; j = i++) if ((p[i][1] > y) !== (p[j][1] > y) && x < (p[j][0] - p[i][0]) * (y - p[i][1]) / (p[j][1] - p[i][1]) + p[i][0]) c = !c; return c; }
  S.hit = function (e) {
    var b = this.c2.getBoundingClientRect(), x = e.clientX - b.left, y = e.clientY - b.top, i;
    for (i = this.marks.length - 1; i >= 0; i--) { var m = this.marks[i]; if (Math.abs(m.x - x) <= m.r && Math.abs(m.y - y) <= (m.h || m.r)) return m.go; }
    for (i = this.hits.length - 1; i >= 0; i--) if (this.hits[i].a > .5 && inside(this.hits[i].poly, x, y)) return this.hits[i].go;
    return null;
  };
  S.frame = function (t) {
    if (!this.W) { this.resize(); return; }
    if (this.anim) { if (this.last) this.frames.push(t - this.last); this.step(t); }
    this.last = this.anim ? t : 0;
    var was = this.dirty;
    if (this.dirty) { this.vmMarks = []; this.drawStatic(); this.dirty = false; }
    if (was || !still.matches) this.drawFx(t);
  };
  /* children of the current place, for keyboard and touch */
  S.children = function () {
    var p = this.path, k = this.kind(p);
    var mk = function (go, label, st) { return { go: go, label: label, st: st || 'ok' }; };
    var self = this;
    if (k === 'site') return M.buildings.map(function (b) { return mk([b.id], b.name, worst(M.devices.filter(function (d) { return d.b === b.id; }).map(function (d) { return d.id; }))); });
    if (k === 'building') return M.building(p[0]).floors.slice().reverse().map(function (f) { return mk([p[0], f.f], f.name, self.worstFloor(p[0], f.f)); });
    if (k === 'floor') return M.roomsOf(p[1]).map(function (r) { return mk([p[0], p[1], r.id], r.name, worst(M.devices.filter(function (d) { return d.b === p[0] && d.f === p[1] && d.room === r.id; }).map(function (d) { return d.id; }))); });
    if (k === 'room') {
      var racks = M.racks.filter(function (r) { return r.b === p[0] && r.f === p[1] && r.room === p[2]; });
      return racks.map(function (r) { return mk(p.concat([r.id]), r.name, worst(r.units.concat(r.side).filter(function (n) { return n.id; }).map(function (n) { return n.id; }))); })
        .concat(M.devices.filter(function (d) { return !d.rack && d.b === p[0] && d.f === p[1] && d.room === p[2]; }).map(function (d) { return mk(p.concat([d.id]), d.name, M.state(d.id)); }));
    }
    if (k === 'rack') return M.rack(p[3]).units.concat(M.rack(p[3]).side).filter(function (n) { return n.id; }).map(function (n) { return mk(p.slice(0, 4).concat([n.id]), (n.at === 'front' ? 'U' + n.u : n.at) + ' ' + n.name, M.state(n.id)); });
    if (p.length >= 5 && M.byId[p[4]] && M.byId[p[4]].virt) return M.vms.filter(function (v) { return v.host === p[4]; }).map(function (v) { return mk(p.slice(0, 5).concat([v.id]), v.name, M.state(v.id)); });
    return [];
  };
  S.up = function () { if (this.path.length) this.go(this.path.slice(0, -1)); };

  SiteMap.drawFront = drawFront; SiteMap.rackText = rackText; SiteMap.shape = shape; SiteMap.WORD = WORD; SiteMap.RANK = RANK; SiteMap.worst = worst; SiteMap.calm = calm; SiteMap.unitTop = unitTop;
  window.SiteMap = SiteMap;
  /* theme: ?theme=dark|light, else the page default; the button switches */
  window.setTheme = function (t, map) { document.documentElement.setAttribute('data-theme', t); if (map) map.theme(); };
  window.startTheme = function (def) { var m = /[?&]theme=(dark|light)/.exec(location.search); window.setTheme(m ? m[1] : def); };
  window.icon = function (st) {
    var p = { ok: '<circle cx="8" cy="8" r="5.5"/>', warn: '<path d="M8 1.5 15 14H1z"/>', crit: '<path d="M8 0.5 15.500 8 8 15.500 0.500 8z"/>', unk: '<path fill="none" stroke="currentColor" stroke-width="2.500" d="M3 3h10v10H3z"/>', ack: '<circle cx="8" cy="8" r="6.500"/>', off: '<path d="M3 2h3.5v12H3zM9.5 2H13v12H9.5z"/>', none: '<circle cx="8" cy="8" r="4.5" fill="none" stroke="currentColor" stroke-width="1.5"/>' }[st];
    return '<svg class="ic ' + st + '" viewBox="0 0 16 16" aria-hidden="true">' + p + '</svg>';
  };
})();
