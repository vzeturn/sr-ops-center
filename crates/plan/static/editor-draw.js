'use strict';
/* The drawing: site and floor as SVG in screen pixels. y = 0 is the front, at the bottom of the screen. */
(function () {
  var ED = window.ED; if (!ED) return;
  var P = window.Plan, T = window.SEED.types, esc = ED.esc, num = ED.num, svg = ED.$('edSvg');
  var cam = ED.cam = { z: 12, ox: 60, oy: 500 };
  var X = ED.X = function (x) { return cam.ox + x * cam.z; };
  var Y = ED.Y = function (y) { return cam.oy - y * cam.z; };
  ED.world = function (e) { var r = svg.getBoundingClientRect(); return { x: (e.clientX - r.left - cam.ox) / cam.z, y: (cam.oy - (e.clientY - r.top)) / cam.z, sx: e.clientX - r.left, sy: e.clientY - r.top }; };
  function size() { var r = svg.getBoundingClientRect(); return { w: r.width || 800, h: r.height || 600 }; }
  function bounds() {
    if (ED.view === 'floor') { var h = P.floor(ED.s.doc, ED.fid); return { x: 0, y: 0, w: h.b.w, d: h.b.d }; }
    var bs = ED.s.doc.buildings; if (!bs.length) return { x: 0, y: 0, w: 100, d: 50 };
    return P.box(bs.reduce(function (a, b) { a.push([b.x, b.y], [b.x + b.w, b.y + b.d]); return a; }, []));
  }
  ED.fit = function () {
    var b = bounds(), s = size(), m = 56;
    cam.z = Math.max(1, Math.min(80, Math.min((s.w - 2 * m) / b.w, (s.h - 2 * m) / b.d)));
    cam.ox = s.w / 2 - (b.x + b.w / 2) * cam.z; cam.oy = s.h / 2 + (b.y + b.d / 2) * cam.z;
  };
  ED.zoomAt = function (f, sx, sy) {
    var s = size(); if (sx === undefined) { sx = s.w / 2; sy = s.h / 2; }
    var z = Math.max(1, Math.min(120, cam.z * f)), k = z / cam.z;
    cam.ox = sx - (sx - cam.ox) * k; cam.oy = sy - (sy - cam.oy) * k; cam.z = z; ED.draw();
  };
  ED.centre = function (x, y) { var s = size(); if (cam.z < 18) cam.z = 18; cam.ox = s.w / 2 - x * cam.z; cam.oy = s.h / 2 + y * cam.z; ED.draw(); };
  ED.acts.zin = function () { ED.zoomAt(1.25); };
  ED.acts.zout = function () { ED.zoomAt(.8); };
  ED.acts.zfit = function () { ED.fit(); ED.draw(); };

  function r(x, y, w, d, cls, extra) { return '<rect x="' + X(x).toFixed(1) + '" y="' + Y(y + d).toFixed(1) + '" width="' + Math.max(0, w * cam.z).toFixed(1) + '" height="' + Math.max(0, d * cam.z).toFixed(1) + '" class="' + cls + '" ' + (extra || '') + '/>'; }
  function txt(sx, sy, s, cls) { return '<text x="' + sx.toFixed(1) + '" y="' + sy.toFixed(1) + '" class="' + (cls || '') + '">' + esc(s) + '</text>'; }
  function cut(s, px) { var n = Math.floor(px / 7.4); return s.length <= n ? s : n < 3 ? '' : s.slice(0, n - 1) + '…'; }
  function pathOf(pts, open) { return 'M' + pts.map(function (p) { return X(p[0]).toFixed(1) + ' ' + Y(p[1]).toFixed(1); }).join('L') + (open ? '' : 'Z'); }
  function line(x1, y1, x2, y2, cls) { return '<line x1="' + x1.toFixed(1) + '" y1="' + y1.toFixed(1) + '" x2="' + x2.toFixed(1) + '" y2="' + y2.toFixed(1) + '" class="' + cls + '"/>'; }
  function grid(x0, y0, x1, y1, fine) {
    var step = cam.z * fine >= 7 ? fine : cam.z * 1 >= 7 ? 1 : 5, major = fine < 1 ? 5 : 10, a = '', b = '', v;
    for (v = Math.ceil(x0 / step) * step; v <= x1; v += step) { var s = 'M' + X(v).toFixed(1) + ' ' + Y(y0).toFixed(1) + 'V' + Y(y1).toFixed(1); if (Math.abs(v % major) < .01) b += s; else a += s; }
    for (v = Math.ceil(y0 / step) * step; v <= y1; v += step) { var t = 'M' + X(x0).toFixed(1) + ' ' + Y(v).toFixed(1) + 'H' + X(x1).toFixed(1); if (Math.abs(v % major) < .01) b += t; else a += t; }
    return '<path class="grid" d="' + a + '"/><path class="grid major" d="' + b + '"/>';
  }
  function handles(b, kind) {
    var xs = [b.x, b.x + b.w / 2, b.x + b.w], ys = [b.y, b.y + b.d / 2, b.y + b.d], nx = ['w', '', 'e'], ny = ['s', '', 'n'], h = '', i, j;
    for (i = 0; i < 3; i++) for (j = 0; j < 3; j++) { if (i === 1 && j === 1) continue; var n = ny[j] + nx[i];
      h += '<g data-k="handle" data-h="' + n + '" data-of="' + kind + '" class="h ' + n + '"><rect class="hit" x="' + (X(xs[i]) - 11) + '" y="' + (Y(ys[j]) - 11) + '" width="22" height="22"/><rect class="handle" x="' + (X(xs[i]) - 4) + '" y="' + (Y(ys[j]) - 4) + '" width="8" height="8"/></g>'; }
    return h;
  }
  function dims(b) {
    return '<g class="dim">' + txt(X(b.x + b.w / 2), Y(b.y + b.d) - 12, num(b.w) + ' m', 'mid') + '<text class="mid" transform="translate(' + (X(b.x) - 12) + ' ' + Y(b.y + b.d / 2) + ') rotate(-90)">' + num(b.d) + ' m</text></g>';
  }

  function thing(t) {
    var sel = ED.sel.indexOf(t.id) >= 0 ? ' sel' : '', a = 'data-k="thing" data-id="' + t.id + '"', x = X(t.x), y = Y(t.y + t.d), w = t.w * cam.z, d = t.d * cam.z, h = '<g ' + a + ' class="t ' + t.kind + sel + '">', i;
    if (t.kind === 'label') return h + r(t.x, t.y, t.w, t.d, 'hit') + txt(x + w / 2, y + d / 2 + 5, t.text || 'Label', 'mid label') + '</g>';
    if (t.kind === 'door') {
      var turn = t.turn || 0, horiz = t.w >= t.d, L = horiz ? w : d, cx, cy;
      h += r(t.x, t.y, t.w, t.d, 'gap') + r(t.x - (t.w < .4 ? .2 : 0), t.y - (t.d < .4 ? .2 : 0), t.w < .4 ? t.w + .4 : t.w, t.d < .4 ? t.d + .4 : t.d, 'hit');
      var flip = turn >= 180 ? -1 : 1;
      if (horiz) { cx = x; cy = y + d / 2; h += '<path class="swing" d="M' + cx + ' ' + cy + 'v' + (-flip * L) + 'A' + L + ' ' + L + ' 0 0 ' + (flip > 0 ? 1 : 0) + ' ' + (cx + L) + ' ' + cy + '"/>'; }
      else { cx = x + w / 2; cy = y + d; h += '<path class="swing" d="M' + cx + ' ' + cy + 'h' + (flip * L) + 'A' + L + ' ' + L + ' 0 0 ' + (flip > 0 ? 0 : 1) + ' ' + cx + ' ' + (cy - L) + '"/>'; }
      return h + '</g>';
    }
    h += r(t.x, t.y, t.w, t.d, 'body');
    if (t.kind === 'wall') h += r(t.x - (t.w < .6 ? .2 : 0), t.y - (t.d < .6 ? .2 : 0), t.w < .6 ? t.w + .4 : t.w, t.d < .6 ? t.d + .4 : t.d, 'hit');
    if (t.kind === 'stairs') { var tall = t.turn % 180 === 90; for (i = 1; i < 8; i++) h += tall ? line(x + i * w / 8, y, x + i * w / 8, y + d, 'det') : line(x, y + i * d / 8, x + w, y + i * d / 8, 'det'); }
    if (t.kind === 'lift') h += line(x, y, x + w, y + d, 'det') + line(x + w, y, x, y + d, 'det');
    if (t.kind === 'shelf') for (i = 1; i < 6; i++) h += t.w >= t.d ? line(x + i * w / 6, y, x + i * w / 6, y + d, 'det') : line(x, y + i * d / 6, x + w, y + i * d / 6, 'det');
    if (t.kind === 'line') h += t.w >= t.d ? line(x, y + d / 2, x + w, y + d / 2, 'det dash') : line(x + w / 2, y, x + w / 2, y + d, 'det dash');
    if (t.text) h += txt(x + w / 2, y + d / 2 + 4, cut(t.text, w), 'mid small');
    return h + '</g>';
  }
  function room(q) {
    var sel = ED.sel.indexOf(q.id) >= 0 ? ' sel' : '', h = '<g data-k="room" data-id="' + q.id + '" class="room ' + q.kind + sel + '">';
    h += q.pts ? '<path class="body" d="' + pathOf(q.pts) + '"/>' : r(q.x, q.y, q.w, q.d, 'body');
    return h + '</g>';
  }
  var ruler = document.createElement('canvas').getContext('2d');
  function wide(s, font) { ruler.font = font + ' ' + getComputedStyle(svg).fontFamily; return ruler.measureText(s).width; }
  function hit(a, list) { return list.some(function (b) { return a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]; }); }
  /* room names lie on top of everything, each on a small ground, in a corner that is free if there is one */
  function roomNames(f, taken) {
    return '<g class="names">' + f.rooms.map(function (q) {
      var w = q.w * cam.z, d = q.d * cam.z, label = cut(q.name, w - 12), sel = ED.sel.indexOf(q.id) >= 0;
      if (!label || d <= 26) return '';
      var x = X(q.x) + 7, top = Y(q.y + q.d) + 18, tw = wide(label, '800 13px') + 8;
      var size = d > 44 && !q.pts && w > 90 ? num(q.w) + ' × ' + num(q.d) + ' m · ' + Math.round(q.w * q.d) + ' m²' : '', sw = size ? wide(size, '500 11px') + 8 : 0;
      var y = top, low = Y(q.y) - (size ? 24 : 8);
      if (hit([x - 4, top - 13, x - 4 + tw, top + 4], taken) && low > top && !hit([x - 4, low - 13, x - 4 + tw, low + 4], taken)) y = low;
      for (var right = X(q.x + q.w) - tw - 3, to = x; y === top && to < right; to += 12) if (!hit([to - 4, top - 13, to - 4 + tw, top + 4], taken)) { x = to; break; }
      var h = '<rect class="under" x="' + (x - 4) + '" y="' + (y - 13) + '" width="' + tw + '" height="17"/>' + txt(x, y, label, 'rname');
      if (size && (sel || !hit([x - 4, y + 4, x - 4 + sw, y + 20], taken))) h += '<rect class="under" x="' + (x - 4) + '" y="' + (y + 4) + '" width="' + sw + '" height="16"/>' + txt(x, y + 16, size, 'rsize');
      return h;
    }).join('') + '</g>';
  }
  function marker(id, d, p) {
    var sel = ED.sel.indexOf(id) >= 0 ? ' sel' : '', h = '<g data-k="device" data-id="' + esc(id) + '" class="dev ' + d.type + sel + '" role="img" aria-label="' + esc(d.name) + '"><title>' + esc(d.name + ' · ' + T[d.type].name) + '</title>';
    if (d.type === 'rack') {
      var w = Math.max(30, .8 * cam.z), dp = Math.max(30, 1.1 * cam.z);
      /* turn 0: the front door faces the front of the building; 90, 180, 270 go clockwise */
      var t = p.turn || 0, tall = t % 180 === 0 ? dp : w;
      h += '<g transform="translate(' + X(p.x) + ' ' + Y(p.y) + ') rotate(' + t + ')"><rect class="rk" x="' + (-w / 2) + '" y="' + (-dp / 2) + '" width="' + w + '" height="' + dp + '"/><path class="doorarc" d="M' + (-w / 2) + ' ' + (dp / 2) + 'v' + w + 'A' + w + ' ' + w + ' 0 0 0 ' + (w / 2) + ' ' + (dp / 2) + '"/><line class="rfront" x1="' + (-w / 2) + '" y1="' + (dp / 2) + '" x2="' + (w / 2) + '" y2="' + (dp / 2) + '"/></g>';
      h += '<path class="ico" transform="translate(' + (X(p.x) - 9) + ' ' + (Y(p.y) - 9) + ') scale(.9)" d="' + ED.iconPath('rack') + '"/>';
      h += txt(X(p.x), t === 0 ? Y(p.y) - tall / 2 - 7 : Y(p.y) + tall / 2 + 14, d.name, 'mid dname');
    } else {
      var rad = cam.z < 9 ? 8 : 14, k = rad / 14;
      h += '<circle class="hit" cx="' + X(p.x) + '" cy="' + Y(p.y) + '" r="' + Math.max(rad, 16) + '"/><circle class="mk" cx="' + X(p.x) + '" cy="' + Y(p.y) + '" r="' + rad + '"/><path class="ico" transform="translate(' + (X(p.x) - 10 * k * .9) + ' ' + (Y(p.y) - 10 * k * .9) + ') scale(' + (k * .9) + ')" d="' + ED.iconPath(d.type) + '"/>';
      if (cam.z >= 24 || sel) h += txt(X(p.x), Y(p.y) + rad + 13, d.name, 'mid dname');
    }
    return h + '</g>';
  }

  function floorSvg(s) {
    var h = P.floor(ED.s.doc, ED.fid), b = h.b, f = h.f, out = '', idx = P.index(ED.s);
    var outline = b.outline || [[0, 0], [b.w, 0], [b.w, b.d], [0, b.d]];
    out += '<path class="slab" d="' + pathOf(outline) + '"/>';
    if (f.picture) out += '<image href="' + esc(f.picture.src) + '" x="' + X(f.picture.x) + '" y="' + Y(f.picture.y + f.picture.d) + '" width="' + f.picture.w * cam.z + '" height="' + f.picture.d * cam.z + '" opacity="' + f.picture.opacity + '" preserveAspectRatio="none"/>';
    out += grid(Math.max(-40, -cam.ox / cam.z), Math.max(-40, (cam.oy - s.h) / cam.z), Math.min(b.w + 40, (s.w - cam.ox) / cam.z), Math.min(b.d + 40, cam.oy / cam.z), .5);
    out += '<g class="' + (f.picture ? 'over' : '') + '">' + f.rooms.map(room).join('') + '</g>';
    out += '<path class="outline" d="' + pathOf(outline) + '"/>';
    out += f.things.map(thing).join('');
    var taken = f.things.filter(function (t) { return t.kind !== 'door'; }).map(function (t) { return [X(t.x), Y(t.y + t.d), X(t.x + t.w), Y(t.y)]; });
    Object.keys(ED.s.doc.places).forEach(function (id) {
      var p = ED.s.doc.places[id]; if (p.floor !== f.id || !idx[id]) return;
      out += marker(id, idx[id], p);
      var half = idx[id].type === 'rack' ? Math.max(30, 1.1 * cam.z) / 2 + 4 : 16; taken.push([X(p.x) - half, Y(p.y) - half, X(p.x) + half, Y(p.y) + half]);
    });
    out += roomNames(f, taken);
    out += txt(X(b.w / 2), Y(0) + 22, 'Front · ' + num(b.w) + ' × ' + num(b.d) + ' m', 'mid edge');
    var items = f.rooms.concat(f.things);
    if (ED.sel.length === 1) items.forEach(function (it) {
      if (it.id !== ED.sel[0]) return;
      if (it.pts) { out += it.pts.map(function (p, i) { return '<g data-k="vertex" data-i="' + i + '" class="h v"><circle class="hit" cx="' + X(p[0]) + '" cy="' + Y(p[1]) + '" r="12"/><circle class="handle" cx="' + X(p[0]) + '" cy="' + Y(p[1]) + '" r="5"/></g>'; }).join(''); }
      else out += dims(it) + handles(it, 'item');
    });
    return out;
  }
  function siteSvg(s) {
    var doc = ED.s.doc, out = grid(-cam.ox / cam.z, (cam.oy - s.h) / cam.z, (s.w - cam.ox) / cam.z, cam.oy / cam.z, 5);
    doc.buildings.forEach(function (b) {
      var sel = ED.sel.indexOf(b.id) >= 0, n = b.floors.reduce(function (a, f) { return a + P.onFloor(ED.s, f.id).length; }, 0);
      var pts = (b.outline || [[0, 0], [b.w, 0], [b.w, b.d], [0, b.d]]).map(function (p) { return [p[0] + b.x, p[1] + b.y]; });
      out += '<g data-k="building" data-id="' + b.id + '" class="bld' + (sel ? ' sel' : '') + '"><path class="body" d="' + pathOf(pts) + '"/>';
      var top = b.floors[0]; if (top) out += top.rooms.map(function (q) { return r(b.x + q.x, b.y + q.y, q.w, q.d, 'ghostroom'); }).join('');
      var cx = X(b.x + b.w / 2), cy = Y(b.y + b.d / 2), w = b.w * cam.z;
      out += '<rect class="tag" x="' + (cx - Math.min(w - 8, 220) / 2) + '" y="' + (cy - 26) + '" width="' + Math.max(0, Math.min(w - 8, 220)) + '" height="52"/>' + txt(cx, cy - 6, cut(b.name, w), 'mid bname') + txt(cx, cy + 15, cut(b.floors.length + ' floors · ' + n + ' devices', w), 'mid rsize') + '</g>';
      if (sel && ED.sel.length === 1) out += dims(b) + handles(b, 'building');
    });
    out += txt(16, s.h - 14, 'Seen from above. Front of the site is at the bottom. Double-click a building to draw its floors.', 'front');
    return out;
  }
  ED.draw = function () {
    if (ED.view === 'rack') return;
    var s = size(), out = ED.view === 'floor' && P.floor(ED.s.doc, ED.fid) ? floorSvg(s) : siteSvg(s);
    (ED.guides || []).forEach(function (g) { out += g.axis === 'x' ? line(X(g.v), 0, X(g.v), s.h, 'guide') : line(0, Y(g.v), s.w, Y(g.v), 'guide'); });
    var g = ED.ghost;
    if (g) out += r(g.x, g.y, g.w, g.d, 'ghost') + '<g class="dim">' + txt(X(g.x + g.w / 2), Y(g.y + g.d) - 10, num(g.w) + ' × ' + num(g.d) + ' m', 'mid') + '</g>';
    if (ED.poly && ED.poly.length) {
      var pts = ED.cursor ? ED.poly.concat([[ED.cursor.x, ED.cursor.y]]) : ED.poly;
      out += '<path class="ghost" d="' + pathOf(pts, true) + '"/>' + ED.poly.map(function (p, i) { return '<circle class="handle' + (i ? '' : ' first') + '" cx="' + X(p[0]) + '" cy="' + Y(p[1]) + '" r="' + (i ? 4 : 7) + '"/>'; }).join('');
      if (ED.cursor) { var a = ED.poly[ED.poly.length - 1]; out += '<g class="dim">' + txt(X(ED.cursor.x) + 12, Y(ED.cursor.y) - 12, num(Math.hypot(ED.cursor.x - a[0], ED.cursor.y - a[1])) + ' m') + '</g>'; }
    }
    if (ED.cal && ED.cal.length) { var c2 = ED.cal[1] || ED.cursor || ED.cal[0]; out += line(X(ED.cal[0].x), Y(ED.cal[0].y), X(c2.x), Y(c2.y), 'cal'); }
    if (ED.armed.length && ED.cursor && ED.view === 'floor') ED.armed.forEach(function (id, i) { var d = P.device(ED.s, id), px = ED.cursor.x + i * 1.5; out += '<circle class="ghost" cx="' + X(px) + '" cy="' + Y(ED.cursor.y) + '" r="15"/><path class="ico" transform="translate(' + (X(px) - 9) + ' ' + (Y(ED.cursor.y) - 9) + ') scale(.9)" d="' + ED.iconPath(d.type) + '"/>'; });
    if (ED.marquee) { var m = ED.marquee; out += '<rect class="marquee" x="' + Math.min(m.x0, m.x1) + '" y="' + Math.min(m.y0, m.y1) + '" width="' + Math.abs(m.x1 - m.x0) + '" height="' + Math.abs(m.y1 - m.y0) + '"/>'; }
    svg.innerHTML = out;
    svg.setAttribute('data-tool', ED.armed.length ? 'place' : ED.tool);
    ED.$('edZoom').innerHTML = '<button type="button" data-act="zout" title="Zoom out" aria-label="Zoom out">&minus;</button><span>' + Math.round(cam.z / 12 * 100) + ' %</span><button type="button" data-act="zin" title="Zoom in" aria-label="Zoom in">+</button><button type="button" data-act="zfit" title="Fit to the window (0)">Fit</button>';
  };
  ED.redraw = function () { if (ED.raf) return; ED.raf = requestAnimationFrame(function () { ED.raf = 0; ED.draw(); }); };
})();
