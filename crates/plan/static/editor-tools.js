'use strict';
/* Mouse, touch and keys on the drawing. */
(function () {
  var ED = window.ED; if (!ED) return;
  var P = window.Plan, T = window.SEED.types, num = ED.num, $ = ED.$, svg = $('edSvg'), drag = null, space = false;
  var TOOLS = [['select', 'Select', 'V'], ['hand', 'Hand', 'H'], null, ['room', 'Room', 'R'], ['poly', 'Free shape', 'P'], ['wall', 'Wall', 'W'], ['door', 'Door', 'D', 'doorway'], null, ['machine', 'Machine', 'M'], ['line', 'Line', 'N'], ['shelf', 'Shelf', 'S'], ['desk', 'Desk', 'K'], ['stairs', 'Stairs', 'E'], ['lift', 'Lift', 'I'], ['label', 'Label', 'T', 'text']];
  var SITE = [['select', 'Select', 'V'], ['hand', 'Hand', 'H'], null, ['building', 'Draw a building', 'B']];
  var HIGH = { machine: 1.6, line: .5, shelf: 2.2, desk: .75, wall: 3, door: 2.1, stairs: 3, lift: 3, label: 0 };
  var SIZE = { room: [6, 5], machine: [2.5, 2], line: [12, 1], shelf: [6, 1], desk: [1.5, 1], stairs: [3, 5], lift: [2.5, 2.5] };
  var half = function (v) { return Math.round(v * 2) / 2; }, mm = function (v) { return Math.round(v * 100) / 100; };

  ED.toolbar = function () {
    var list = ED.view === 'site' ? SITE : ED.view === 'floor' ? TOOLS : [];
    $('edTools').innerHTML = list.map(function (t) { return t ? '<button type="button" data-act="tool" data-tool="' + t[0] + '" aria-pressed="' + (ED.tool === t[0] && !ED.armed.length) + '" title="' + t[1] + ' (' + t[2] + ')" aria-label="' + t[1] + ', key ' + t[2] + '">' + ED.icon(t[3] || t[0]) + '<small>' + t[2] + '</small></button>' : '<hr>'; }).join('');
    hint();
  };
  var HINTS = { select: 'Click to select, drag to move. Shift adds. Drag on empty ground to box-select. Q turns by 90 degrees.', hand: 'Drag to move the view. Wheel zooms.', room: 'Drag to draw a room. Alt switches snapping off.', poly: 'Click each corner. Click the first corner or press Enter to close. Esc cancels.', wall: 'Drag along the wall.', door: 'Click on a wall or a room edge.', label: 'Click where the text goes.', building: 'Drag to draw a building.' };
  function hint() {
    var h = ED.armed.length ? 'Click the place for ' + ED.armed.map(function (id) { return P.device(ED.s, id).name; }).slice(0, 3).join(', ') + (ED.armed.length > 3 ? ' and ' + (ED.armed.length - 3) + ' more' : '') + '. Enter: middle of the floor. Esc: cancel.' : ED.cal ? 'Click both ends of a line whose length you know.' : ED.polyFor ? 'Click each corner of the floor outline, then the first corner again.' : ED.view === 'rack' ? 'Drag a device to a U. Taken places are refused.' : HINTS[ED.tool] || 'Drag to draw.';
    $('edHint').textContent = h;
  }
  ED.setTool = function (t) { ED.tool = t; ED.poly = null; ED.polyFor = null; ED.cal = null; ED.ghost = null; ED.armed = []; ED.toolbar(); ED.draw(); ED.panel(); };
  ED.acts.tool = function (el) { ED.setTool(el.getAttribute('data-tool')); };

  function floor() { return P.floor(ED.s.doc, ED.fid); }
  function items() { var f = floor().f; return f.rooms.concat(f.things); }
  function byId(id) { return items().filter(function (i) { return i.id === id; })[0]; }
  /* edges that a drawing snaps to */
  function edges(skip) {
    var xs = [], ys = [], list;
    if (ED.view === 'site') list = ED.s.doc.buildings; else { var h = floor(); list = items().concat([{ id: '', x: 0, y: 0, w: h.b.w, d: h.b.d }]); }
    list.forEach(function (i) { if (skip[i.id] || i.kind === 'label') return; xs.push(i.x, i.x + i.w); ys.push(i.y, i.y + i.d); });
    return { x: xs, y: ys };
  }
  /* shift that puts one of vals on an edge, else the first on the grid */
  function snapShift(vals, list, axis, off) {
    if (off) return 0;
    var best = null, tol = 8 / ED.cam.z, g = ED.view === 'site' ? 1 : .5;
    vals.forEach(function (v) { list.forEach(function (e) { var d = e - v; if (Math.abs(d) <= tol && (!best || Math.abs(d) < Math.abs(best.d))) best = { d: d, e: e }; }); });
    if (best) { ED.guides.push({ axis: axis, v: best.e }); return best.d; }
    return Math.round(vals[0] / g) * g - vals[0];
  }
  function point(p, off, skip) {
    var e = edges(skip || {}); ED.guides = [];
    return { x: mm(p.x + snapShift([p.x], e.x, 'x', off)), y: mm(p.y + snapShift([p.y], e.y, 'y', off)) };
  }

  function addThing(kind, box, text, turn) {
    var t = { kind: kind, x: mm(box.x), y: mm(box.y), w: mm(box.w), d: mm(box.d), h: HIGH[kind], turn: turn || 0, text: text || '' };
    if (ED.run('Added ' + kind, function (s) { return P.op.addItems(s, ED.fid, { things: [t] }); })) { ED.sel = ED.added.slice(); ED.tab = 'props'; ED.render(); }
  }
  function addRoom(box, pts) {
    var n = floor().f.rooms.length + 1;
    var q = { name: 'Room ' + n, kind: 'office', x: mm(box.x), y: mm(box.y), w: mm(box.w), d: mm(box.d), pts: pts || null };
    if (ED.run('Added ' + q.name, function (s) { return P.op.addItems(s, ED.fid, { rooms: [q] }); })) {
      ED.sel = ED.added.slice(); ED.tab = 'props'; ED.tool = 'select'; ED.render();
    }
  }
  function door(p) {
    var best = null;
    floor().f.rooms.forEach(function (q) {
      if (q.pts) return;
      [[true, q.y, q.x, q.x + q.w], [true, q.y + q.d, q.x, q.x + q.w], [false, q.x, q.y, q.y + q.d], [false, q.x + q.w, q.y, q.y + q.d]].forEach(function (e) {
        var along = e[0] ? p.x : p.y, across = e[0] ? p.y : p.x, d = Math.abs(across - e[1]);
        if (along >= e[2] && along <= e[3] && d < Math.max(.6, 10 / ED.cam.z) && (!best || d < best.d)) best = { d: d, h: e[0], at: e[1], a: Math.max(e[2], Math.min(e[3] - 1, half(along - .5))) };
      });
    });
    if (!best) { addThing('door', { x: half(p.x - .5), y: half(p.y) - .1, w: 1, d: .2 }); return; }
    addThing('door', best.h ? { x: best.a, y: best.at - .1, w: 1, d: .2 } : { x: best.at - .1, y: best.a, w: .2, d: 1 });
  }
  ED.finishPoly = function () {
    var pts = ED.poly, forOutline = ED.polyFor; ED.poly = null; ED.polyFor = null;
    if (!pts || pts.length < 3) { ED.say('A shape needs at least three corners.', 'bad'); ED.draw(); return; }
    if (forOutline) { ED.run('Changed the floor outline', function (s) { return P.op.setOutline(s, ED.bid, pts); }); ED.setTool('select'); ED.fit(); ED.draw(); return; }
    addRoom(P.box(pts), pts);
  };

  /* put devices from the list on the floor, several in a row */
  ED.placeAt = function (ids, x, y) {
    var h = floor(), places = {}, rack = null, idx = P.index(ED.s);
    var on = ED.s.doc.places;
    Object.keys(on).forEach(function (r) { if (on[r].floor === ED.fid && idx[r].type === 'rack' && Math.abs(on[r].x - x) <= Math.max(.5, 16 / ED.cam.z) && Math.abs(on[r].y - y) <= Math.max(.6, 20 / ED.cam.z)) rack = r; });
    var s = ED.s, fail = null;
    var spots = ids.length > 1 ? around(h.b, x, y, ids.length) : null;
    ids.forEach(function (id) {
      var d = idx[id], place;
      if (rack && ids.indexOf(rack) < 0 && T[d.type].rackable) {
        var sl = P.slot(s, id, rack, 1, 'front'); if (!sl) { fail = 'No room left in ' + idx[rack].name + ' for ' + d.name + '.'; return; }
        place = { rack: rack, u: sl.u, side: sl.side };
      } else {
        if (!T[d.type].floor) { fail = d.name + ' stands in a rack. Drop it on a rack.'; return; }
        var at = spots ? spots.shift() : [x, y], px = half(at[0]), py = half(at[1]);
        place = { floor: ED.fid, x: Math.max(.5, Math.min(h.b.w - .5, px)), y: Math.max(.5, Math.min(h.b.d - .5, py)) };
      }
      places[id] = place; s = P.op.place(s, one(id, place));
    });
    var n = Object.keys(places).length;
    if (!n) { ED.say(fail || 'Nothing placed.', 'bad'); return; }
    var label = n === 1 ? 'Placed ' + idx[Object.keys(places)[0]].name : 'Placed ' + n + ' devices';
    ED.armed = [];
    if (ED.run(label, function () { return s; })) {
      ED.sel = Object.keys(places).filter(function (id) { return places[id].floor; }); ED.render();
      var where = rack && n === 1 && places[ids[0]] && places[ids[0]].rack ? ' in ' + idx[rack].name + ' at U' + places[ids[0]].u : '';
      ED.say(label + where + '.' + (fail ? ' ' + fail : ''), fail ? 'bad' : 'good', ['undo', 'Undo']);
    }
  };
  function one(id, p) { var o = {}; o[id] = p; return o; }
  /* n places near a point, inside the walls and next to what stands there, in reading order */
  function around(b, x, y, n) {
    var used = Object.keys(ED.s.doc.places).map(function (k) { return ED.s.doc.places[k]; }).filter(function (p) { return p.floor === ED.fid; });
    for (var step = 2; ; step -= .5) {
      var all = [];
      for (var v = half(y) % step || step; v <= b.d - .5; v += step) for (var u = half(x) % step || step; u <= b.w - .5; u += step) {
        if (step <= .5 || !used.some(function (p) { return Math.abs(p.x - u) < step * .7 && Math.abs(p.y - v) < step * .7; })) all.push([u, v]);
      }
      if (all.length >= n || step <= .5) break;
    }
    var far = function (p) { return Math.max(Math.abs(p[0] - x) / 2, Math.abs(p[1] - y)); };
    all = all.sort(function (p, q) { return far(p) - far(q) || q[1] - p[1] || p[0] - q[0]; });
    while (all.length < n) all = all.concat(all);
    return all.slice(0, n).sort(function (p, q) { return q[1] - p[1] || p[0] - q[0]; });
  }

  function selectedItems() { return ED.sel.map(byId).filter(Boolean); }
  function moved(it, dx, dy) { var p = { x: mm(it.x + dx), y: mm(it.y + dy) }; if (it.pts) p.pts = it.pts.map(function (q) { return [mm(q[0] + dx), mm(q[1] + dy)]; }); return p; }
  /* how far the selection can go before it meets a wall */
  function limit(s, dx, dy) {
    var h = P.floor(s.doc, ED.fid), g = P.SPARE, lo = [-1e9, -1e9], hi = [1e9, 1e9];
    function fit(i, from, to, far, m) { lo[i] = Math.max(lo[i], Math.min(0, m - from)); hi[i] = Math.min(hi[i], Math.max(0, far - m - to)); }
    h.f.rooms.concat(h.f.things).forEach(function (t) { if (ED.sel.indexOf(t.id) < 0) return; fit(0, t.x, t.x + t.w, h.b.w, -g); fit(1, t.y, t.y + t.d, h.b.d, -g); });
    ED.sel.forEach(function (id) { var p = s.doc.places[id]; if (!p || p.floor !== ED.fid) return; fit(0, p.x, p.x, h.b.w, .5); fit(1, p.y, p.y, h.b.d, .5); });
    return { dx: mm(Math.max(lo[0], Math.min(hi[0], dx))), dy: mm(Math.max(lo[1], Math.min(hi[1], dy))) };
  }
  function inside(q) { if (ED.view !== 'floor') return q; var b = floor().b; return { x: Math.max(0, Math.min(b.w, q.x)), y: Math.max(0, Math.min(b.d, q.y)) }; }
  function commitMove(dx, dy) {
    var l = limit(ED.s, dx, dy); dx = l.dx; dy = l.dy;
    if (!dx && !dy) return;
    var patches = {}, places = {}, n = 0;
    selectedItems().forEach(function (it) { patches[it.id] = moved(it, dx, dy); n++; });
    ED.sel.forEach(function (id) { var p = ED.s.doc.places[id]; if (p && p.floor) { places[id] = { floor: p.floor, x: mm(p.x + dx), y: mm(p.y + dy) }; n++; } });
    ED.run('Moved ' + (n === 1 ? nameOf(ED.sel[0]) : n + ' things'), function (s) { return P.op.place(P.op.patchItems(s, ED.fid, patches), places); });
  }
  function nameOf(id) { var d = P.device(ED.s, id); if (d) return d.name; var it = ED.view === 'floor' && byId(id); return it ? it.name || it.kind : 'item'; }

  ED.turnRack = function (id, turn) {
    var q = ED.s.doc.places[id], o = {}; o[id] = { floor: q.floor, x: q.x, y: q.y, turn: turn };
    ED.run('Turned ' + nameOf(id), function (s) { return P.op.place(s, o); });
  };
  ED.turn = function () {
    var list = selectedItems();
    if (!list.length) {
      var one_ = ED.sel.length === 1 && ED.s.doc.places[ED.sel[0]];
      if (one_ && one_.floor && P.device(ED.s, ED.sel[0]).type === 'rack') ED.turnRack(ED.sel[0], ((one_.turn || 0) + 90) % 360);
      return;
    }
    var patches = {};
    list.forEach(function (it) {
      var cx = it.x + it.w / 2, cy = it.y + it.d / 2, p = { x: mm(cx - it.d / 2), y: mm(cy - it.w / 2), w: it.d, d: it.w };
      if (it.pts) p.pts = it.pts.map(function (q) { return [mm(cx - (q[1] - cy)), mm(cy + (q[0] - cx))]; });
      if (it.kind !== undefined && it.turn !== undefined) p.turn = ((it.turn || 0) + 90) % 360;
      if (it.kind === 'door') { var t = p.turn; if (t === 90 || t === 270) { p.x = mm(it.x); p.y = mm(it.y); } else { p.x = mm(it.x); p.y = mm(it.y); } }
      patches[it.id] = p;
    });
    ED.run('Turned ' + (list.length === 1 ? nameOf(list[0].id) : list.length + ' things'), function (s) { return P.op.patchItems(s, ED.fid, patches); });
  };
  ED.copy = function () { var l = selectedItems(), f = floor().f; ED.clip = { rooms: l.filter(function (i) { return f.rooms.indexOf(i) >= 0; }), things: l.filter(function (i) { return f.things.indexOf(i) >= 0; }) }; ED.clip = JSON.parse(JSON.stringify(ED.clip)); var n = l.length; if (n) ED.say('Copied ' + n + '.'); else if (ED.sel.length) ED.say('Devices are not copied. Register a new one in the Device list.', 'bad'); return n; };
  ED.paste = function () {
    if (!ED.clip || !(ED.clip.rooms.length + ED.clip.things.length)) return;
    var c = JSON.parse(JSON.stringify(ED.clip));
    c.rooms.concat(c.things).forEach(function (i) { var m = moved(i, 1, -1); Object.assign(i, m); });
    var n = c.rooms.length + c.things.length;
    if (ED.run('Pasted ' + n, function (s) { return P.op.addItems(s, ED.fid, c); })) { ED.sel = ED.added.slice(); ED.clip = c; ED.render(); }
  };
  ED.duplicate = function () {
    if (ED.view === 'site' && ED.sel[0]) { var b = P.building(ED.s.doc, ED.sel[0]); if (ED.run('Duplicated ' + b.name, function (s) { return P.op.duplicateBuilding(s, b.id); })) { ED.sel = [ED.added]; ED.fit(); ED.render(); } return; }
    if (ED.view !== 'floor') return;
    var keep = ED.clip; if (ED.copy()) ED.paste(); else ED.clip = keep;
  };
  ED.remove = function () {
    if (!ED.sel.length) return;
    if (ED.view === 'site') { ED.delBuilding(ED.sel[0]); return; }
    var devs = ED.sel.filter(function (id) { return P.device(ED.s, id) && ED.s.doc.places[id]; });
    var its = selectedItems().map(function (i) { return i.id; });
    var withRacked = devs.reduce(function (a, id) { return a + P.inRack(ED.s, id).length; }, 0);
    var label = devs.length && !its.length ? 'Took ' + (devs.length === 1 ? nameOf(devs[0]) : devs.length + ' devices') + ' off the map' : 'Deleted ' + (its.length + devs.length === 1 ? nameOf((its[0] || devs[0])) : (its.length + devs.length) + ' things');
    if (ED.run(label, function (s) { return P.op.takeOff(P.op.removeItems(s, ED.fid, its), devs); })) ED.say(label + '.' + (devs.length ? ' Settings are kept.' : '') + (withRacked ? ' ' + withRacked + ' devices stay in the rack, which is now off the map.' : ''), '', ['undo', 'Undo']);
  };

  var lastDown = { at: 0, x: 0, y: 0 };
  function open(k, id) {
    if (k === 'building') { var b = P.building(ED.s.doc, id); if (b.floors[0]) ED.go('floor', b.floors[0].id); }
    else if (k === 'device') { if (P.device(ED.s, id).type === 'rack') ED.openRack(id); else ED.editDevice(id); }
  }
  svg.addEventListener('pointerdown', function (e) {
    var p = ED.world(e), t = e.target.closest('[data-k]'), k = t && t.getAttribute('data-k'), id = t && t.getAttribute('data-id'), off = e.altKey;
    svg.focus(); e.preventDefault(); ED.guides = [];
    if (svg.setPointerCapture) { try { svg.setPointerCapture(e.pointerId); } catch (x) { /* synthetic */ } }
    if (e.button === 1 || space || ED.tool === 'hand') { drag = { kind: 'pan', sx: e.clientX, sy: e.clientY, ox: ED.cam.ox, oy: ED.cam.oy }; return; }
    if (e.button) return;
    /* two quick presses on the same thing open it; the drawing is made anew between them, so the browser's own double-click is not used */
    var now = Date.now(), again = now - lastDown.at < 450 && Math.hypot(e.clientX - lastDown.x, e.clientY - lastDown.y) < 6;
    lastDown = { at: again ? 0 : now, x: e.clientX, y: e.clientY };
    if (again && ED.poly) { ED.finishPoly(); return; }
    if (ED.view === 'floor') {
      if (ED.armed.length) { ED.placeAt(ED.armed, p.x, p.y); return; }
      if (ED.cal) { ED.cal.push({ x: p.x, y: p.y }); if (ED.cal.length === 2) ED.calibrate(); ED.draw(); return; }
      if (ED.tool === 'poly' || ED.polyFor) {
        var q = point(p, off);
        if (ED.poly && ED.poly.length > 2 && Math.hypot(q.x - ED.poly[0][0], q.y - ED.poly[0][1]) < 12 / ED.cam.z) { ED.finishPoly(); return; }
        ED.poly = ED.poly || []; var last = ED.poly[ED.poly.length - 1]; if (!last || last[0] !== q.x || last[1] !== q.y) ED.poly.push([q.x, q.y]); ED.draw(); return;
      }
      if (ED.tool === 'door') { door(p); return; }
      if (ED.tool === 'label') { var at = point(p, off); ED.ask({ title: 'New label', ok: 'Add label', body: ED.field('Text', 'text', '', 'text', 'maxlength="60" required'), run: function (f) { var v = f.elements.text.value.trim(); if (!v) return 'Write the text.'; addThing('label', { x: at.x, y: at.y, w: Math.max(2, half(v.length * .45)), d: 1 }, v); } }); return; }
      if (ED.tool !== 'select') { var a = inside(point(p, off)); drag = { kind: 'draw', a: a, what: ED.tool }; return; }
    } else if (ED.tool === 'building') { var a2 = point(p, off); drag = { kind: 'draw', a: a2, what: 'building' }; return; }
    if (k === 'handle') { var one_ = t.getAttribute('data-of') === 'building' ? P.building(ED.s.doc, ED.sel[0]) : byId(ED.sel[0]); drag = { kind: 'size', h: t.getAttribute('data-h'), of: t.getAttribute('data-of'), from: JSON.parse(JSON.stringify(one_)), base: ED.s }; return; }
    if (k === 'vertex') { drag = { kind: 'vertex', i: +t.getAttribute('data-i'), from: JSON.parse(JSON.stringify(byId(ED.sel[0]))), base: ED.s }; return; }
    if (k) {
      var at2 = ED.sel.indexOf(id);
      if (e.shiftKey) { if (at2 >= 0) ED.sel.splice(at2, 1); else ED.sel.push(id); ED.tab = 'props'; ED.draw(); ED.panel(); return; }
      if (at2 < 0) ED.sel = [id];
      ED.tab = 'props';
      var anchor = k === 'building' ? P.building(ED.s.doc, id) : k === 'device' ? { x: ED.s.doc.places[id].x, y: ED.s.doc.places[id].y, w: 0, d: 0 } : byId(id);
      drag = { kind: 'move', p: p, sx: e.clientX, sy: e.clientY, a: { x: anchor.x, y: anchor.y, w: anchor.w, d: anchor.d }, base: ED.s, dx: 0, dy: 0, k: k, id: id, twice: again };
      ED.draw(); ED.panel(); return;
    }
    if (!e.shiftKey) ED.sel = [];
    if (ED.view === 'floor') drag = { kind: 'box', p: p, keep: ED.sel.slice() }; else drag = { kind: 'pan', sx: e.clientX, sy: e.clientY, ox: ED.cam.ox, oy: ED.cam.oy };
    ED.draw(); ED.panel();
  });

  svg.addEventListener('pointermove', function (e) {
    var p = ED.world(e), off = e.altKey;
    $('edPos').textContent = 'x ' + num(p.x) + ' m, y ' + num(p.y) + ' m';
    if (!drag) {
      if (ED.poly || ED.armed.length || (ED.cal && ED.cal.length === 1)) { ED.cursor = ED.poly ? point(p, off) : { x: p.x, y: p.y }; ED.redraw(); }
      return;
    }
    if (drag.kind === 'pan') { ED.cam.ox = drag.ox + e.clientX - drag.sx; ED.cam.oy = drag.oy + e.clientY - drag.sy; ED.redraw(); return; }
    if (drag.kind === 'box') { ED.marquee = { x0: ED.X(drag.p.x), y0: ED.Y(drag.p.y), x1: p.sx, y1: p.sy }; ED.redraw(); return; }
    if (drag.kind === 'draw') {
      var b = inside(point(p, off)), a = drag.a, g = { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: mm(Math.abs(b.x - a.x)), d: mm(Math.abs(b.y - a.y)) };
      if (drag.what === 'wall') { if (g.w >= g.d) { g.y = a.y - .1; g.d = .2; } else { g.x = a.x - .1; g.w = .2; } }
      ED.ghost = g; drag.moved = g.w > .2 || g.d > .2; ED.redraw(); return;
    }
    if (drag.kind === 'move') {
      if (!drag.on && Math.hypot(e.clientX - drag.sx, e.clientY - drag.sy) < 4) return;
      drag.on = true;
      var skip = {}; ED.sel.forEach(function (i) { skip[i] = 1; }); var ed = edges(skip), A = drag.a, dx = p.x - drag.p.x, dy = p.y - drag.p.y; ED.guides = [];
      dx += snapShift(A.w ? [A.x + dx, A.x + dx + A.w] : [A.x + dx], ed.x, 'x', off); dy += snapShift(A.d ? [A.y + dy, A.y + dy + A.d] : [A.y + dy], ed.y, 'y', off);
      drag.dx = mm(dx); drag.dy = mm(dy); ED.s = drag.base;
      if (ED.view === 'floor') { var lim = limit(drag.base, drag.dx, drag.dy); drag.dx = lim.dx; drag.dy = lim.dy; offMap(e); }
      if (ED.view === 'site') { var bl = P.building(drag.base.doc, drag.id); ED.s = P.op.updateBuilding(drag.base, drag.id, { x: mm(bl.x + drag.dx), y: mm(bl.y + drag.dy) }); }
      else {
        var patches = {}, places = {};
        selectedItems().forEach(function (it) { patches[it.id] = moved(it, drag.dx, drag.dy); });
        ED.s = P.op.patchItems(drag.base, ED.fid, patches);
        ED.sel.forEach(function (i) { var q = ED.s.doc.places[i]; if (q && q.floor) { q.x = mm(q.x + drag.dx); q.y = mm(q.y + drag.dy); } });
      }
      ED.redraw(); return;
    }
    var q2 = point(p, off, (function () { var s = {}; s[ED.sel[0]] = 1; return s; })());
    q2 = drag.of === 'building' ? q2 : inside(q2);
    if (drag.kind === 'vertex') {
      var pts = drag.from.pts.slice(); pts[drag.i] = [q2.x, q2.y]; var bx = P.box(pts); drag.patch = { pts: pts, x: bx.x, y: bx.y, w: bx.w, d: bx.d };
    } else {
      var f = drag.from, x0 = f.x, y0 = f.y, x1 = f.x + f.w, y1 = f.y + f.d, h = drag.h, min = drag.of === 'building' ? 4 : .2;
      if (h.indexOf('w') >= 0) x0 = Math.min(q2.x, x1 - min); if (h.indexOf('e') >= 0) x1 = Math.max(q2.x, x0 + min);
      if (h.indexOf('s') >= 0) y0 = Math.min(q2.y, y1 - min); if (h.indexOf('n') >= 0) y1 = Math.max(q2.y, y0 + min);
      drag.patch = { x: mm(x0), y: mm(y0), w: mm(x1 - x0), d: mm(y1 - y0) };
    }
    /* a size that does not go stays as it was; the reason comes when the button is let go */
    try { ED.s = drag.of === 'building' ? P.op.updateBuilding(drag.base, ED.sel[0], drag.patch) : P.op.patchItems(drag.base, ED.fid, one(ED.sel[0], drag.patch)); drag.why = ''; } catch (x) { drag.why = x.message; }
    ED.redraw();
  });
  /* devices dragged over the list on the right go off the map there */
  function offMap(e) {
    var under = document.elementFromPoint(e.clientX, e.clientY), g = $('edGhost'), devs = ED.sel.filter(function (i) { return P.device(ED.s, i); });
    drag.off = !!(under && under.closest('#edSide')) && devs.length === ED.sel.length ? devs : null;
    if (!drag.off) { g.className = ''; return; }
    if (ED.tab !== 'devices') { drag.tab = ED.tab; ED.tab = 'devices'; ED.panel(); }
    g.innerHTML = ED.icon(P.device(ED.s, devs[0]).type) + '<b>' + ED.esc(nameOf(devs[0])) + (devs.length > 1 ? ' + ' + (devs.length - 1) : '') + '</b><small>Take off the map</small>';
    g.className = 'on'; g.style.left = (e.clientX - 150) + 'px'; g.style.top = (e.clientY + 12) + 'px';
  }
  function stopDrag() {
    if (!drag) return false;
    if (drag.base) ED.s = drag.base; if (drag.tab) ED.tab = drag.tab; if (drag.keep) ED.sel = drag.keep;
    drag = null; ED.ghost = ED.marquee = null; ED.guides = []; $('edGhost').className = ''; ED.draw(); ED.panel(); return true;
  }

  function up(e) {
    var d = drag; drag = null; ED.guides = [];
    if (!d) return;
    if (d.kind === 'draw') {
      var g = ED.ghost; ED.ghost = null;
      if (d.what === 'building') {
        var bx = d.moved && g.w >= 4 && g.d >= 4 ? g : { x: d.a.x, y: d.a.y, w: 32, d: 20 }, n = ED.s.doc.buildings.length + 1;
        ED.ask({ title: 'New building, ' + num(bx.w) + ' × ' + num(bx.d) + ' m', ok: 'Add building', body: '<div class="grid2">' + ED.field('Name', 'name', 'Building ' + n, 'text', 'maxlength="60" required') + ED.field('Short name', 'short', 'B' + n, 'text', 'maxlength="8" required') + '</div>', run: function (f) { var v = f.elements.name.value.trim(); if (!v) return 'A building needs a name.'; ED.addBuilding({ name: v, short: f.elements.short.value.trim(), x: bx.x, y: bx.y, w: bx.w, d: bx.d, layout: 'empty', floors: 1 }); } });
        ED.tool = 'select'; ED.toolbar(); ED.draw(); return;
      }
      if (!d.moved) { var sz = SIZE[d.what]; if (!sz) { ED.draw(); return; } g = { x: d.a.x, y: d.a.y - sz[1], w: sz[0], d: sz[1] }; }
      if (d.what === 'room') { if (g.w < 1 || g.d < 1) { ED.say('A room is at least 1 × 1 m.', 'bad'); ED.draw(); return; } addRoom(g); return; }
      if (g.w < .2) g.w = .2; if (g.d < .2) g.d = .2;
      addThing(d.what, g); return;
    }
    if (d.kind === 'box') {
      var m = ED.marquee; ED.marquee = null;
      if (m) {
        var w = ED.world(e), x0 = Math.min(d.p.x, w.x), x1 = Math.max(d.p.x, w.x), y0 = Math.min(d.p.y, w.y), y1 = Math.max(d.p.y, w.y);
        ED.sel = d.keep.concat(items().filter(function (i) { return i.x >= x0 && i.x + i.w <= x1 && i.y >= y0 && i.y + i.d <= y1; }).map(function (i) { return i.id; }), Object.keys(ED.s.doc.places).filter(function (id) { var q = ED.s.doc.places[id]; return q.floor === ED.fid && q.x >= x0 && q.x <= x1 && q.y >= y0 && q.y <= y1; }));
        ED.sel = ED.sel.filter(function (v, i) { return ED.sel.indexOf(v) === i; });
        if (ED.sel.length) ED.tab = 'props';
      }
      ED.draw(); ED.panel(); return;
    }
    if (d.kind === 'move') {
      var now = ED.s; ED.s = d.base; $('edGhost').className = '';
      if (d.tab) ED.tab = d.tab;
      if (d.off) { ED.takeOff(d.off); ED.panel(); return; }
      if (d.tab) ED.panel();
      if (!d.on || (!d.dx && !d.dy)) { ED.draw(); if (!d.on && d.twice) open(d.k, d.id); return; }
      /* a device dropped on a rack goes into it */
      if (d.k === 'device' && ED.sel.length === 1) {
        var me = P.device(ED.s, d.id), pos = now.doc.places[d.id];
        var hit = Object.keys(ED.s.doc.places).filter(function (r) { var q = ED.s.doc.places[r]; return r !== d.id && q.floor === ED.fid && P.device(ED.s, r).type === 'rack' && Math.abs(q.x - pos.x) <= .6 && Math.abs(q.y - pos.y) <= .8; })[0];
        if (hit && T[me.type].rackable) { ED.placeAt([d.id], ED.s.doc.places[hit].x, ED.s.doc.places[hit].y); return; }
      }
      if (ED.view === 'site') ED.run('Moved ' + P.building(now.doc, d.id).name, function () { return now; }); else commitMove(d.dx, d.dy);
      return;
    }
    if (d.kind === 'size' || d.kind === 'vertex') {
      var next = ED.s; ED.s = d.base;
      if (d.why) { ED.say(d.why, 'bad'); ED.draw(); ED.panel(); }
      else if (d.patch) ED.run('Resized ' + (d.of === 'building' ? P.building(next.doc, ED.sel[0]).name : nameOf(ED.sel[0])), function () { return next; }); else ED.draw();
      return;
    }
    ED.draw();
  }
  svg.addEventListener('pointerup', up);
  svg.addEventListener('pointercancel', stopDrag);
  svg.addEventListener('wheel', function (e) {
    e.preventDefault(); var p = ED.world(e);
    if (e.shiftKey) { ED.cam.ox -= e.deltaY + e.deltaX; ED.redraw(); } else ED.zoomAt(Math.pow(1.0015, -e.deltaY), p.sx, p.sy);
  }, { passive: false });

  document.addEventListener('keydown', function (e) {
    var tag = e.target.tagName, typing = /INPUT|TEXTAREA|SELECT/.test(tag), key = e.key, mod = e.ctrlKey || e.metaKey;
    if (ED.dragStop || drag) { if (key === 'Escape') { if (ED.dragStop) ED.dragStop(); else stopDrag(); } if (key !== ' ') e.preventDefault(); return; }
    if ($('edDialog').className) { if (key === 'Escape') ED.acts.close(); return; }
    if (ED.sheetOpen) {
      if (key === 'Escape') ED.closeSheet();
      else if (mod && /^[zy]$/i.test(key) && (!typing || /checkbox/.test(e.target.type))) { e.preventDefault(); ED.acts[e.shiftKey || /y/i.test(key) ? 'redo' : 'undo'](); }
      return;
    }
    if (typing) { if (key === 'Escape') e.target.blur(); return; }
    var low = key.toLowerCase();
    if (mod && low === 'z') { e.preventDefault(); ED.acts[e.shiftKey ? 'redo' : 'undo'](); return; }
    if (mod && low === 'y') { e.preventDefault(); ED.acts.redo(); return; }
    if (mod && low === 'd') { e.preventDefault(); ED.duplicate(); return; }
    if (mod && low === 'c' && ED.view === 'floor') { e.preventDefault(); ED.copy(); return; }
    if (mod && low === 'v' && ED.view === 'floor') { e.preventDefault(); ED.paste(); return; }
    if (mod && low === 'a' && ED.view === 'floor') { e.preventDefault(); ED.sel = items().map(function (i) { return i.id; }); ED.tab = 'props'; ED.draw(); ED.panel(); return; }
    if (mod) return;
    if (key === ' ') { if (tag !== 'BUTTON' && tag !== 'A') { space = true; e.preventDefault(); } return; }
    if (key === 'Escape') { if (ED.poly || ED.armed.length || ED.cal || ED.tool !== 'select') ED.setTool('select'); else { ED.sel = []; ED.draw(); ED.panel(); } return; }
    /* with the drawing in focus, Tab goes from thing to thing and leaves after the last */
    if (key === 'Tab' && e.target === svg && ED.view !== 'rack') {
      var all = ED.view === 'site' ? ED.s.doc.buildings.map(function (b) { return b.id; }) : items().map(function (i) { return i.id; }).concat(Object.keys(ED.s.doc.places).filter(function (i) { return ED.s.doc.places[i].floor === ED.fid; }));
      var nx = all[ED.sel.length ? all.indexOf(ED.sel[0]) + (e.shiftKey ? -1 : 1) : e.shiftKey ? all.length - 1 : 0];
      ED.sel = nx ? [nx] : []; if (nx) { e.preventDefault(); ED.tab = 'props'; }
      ED.draw(); ED.panel(); svg.setAttribute('aria-label', nx ? 'Drawing. Selected: ' + (ED.view === 'site' ? P.building(ED.s.doc, nx).name : nameOf(nx)) : 'Drawing. Tab goes through what is on it, arrows move the selection, Enter opens it.'); return;
    }
    if (key === 'Enter') {
      if (e.target === svg && ED.sel.length === 1 && !ED.poly && !ED.armed.length) { e.preventDefault(); open(ED.kindOf(ED.sel[0]), ED.sel[0]); return; }
      if (ED.poly) { e.preventDefault(); ED.finishPoly(); }
      else if (ED.armed.length && ED.view === 'floor' && tag !== 'BUTTON') { e.preventDefault(); var h = floor(); ED.placeAt(ED.armed, h.b.w / 2, h.b.d / 2); }
      return;
    }
    if (key === '0') { ED.acts.zfit(); return; }
    if (key === '+' || key === '=') { ED.acts.zin(); return; }
    if (key === '-') { ED.acts.zout(); return; }
    if (key === 'Delete' || key === 'Backspace') { e.preventDefault(); ED.remove(); return; }
    if (low === 'q' && ED.view === 'floor') { ED.turn(); return; }
    if (key.indexOf('Arrow') === 0 && ED.sel.length && tag !== 'BUTTON') {
      e.preventDefault(); var step = e.shiftKey ? 5 : .5, dx = key === 'ArrowLeft' ? -step : key === 'ArrowRight' ? step : 0, dy = key === 'ArrowDown' ? -step : key === 'ArrowUp' ? step : 0;
      if (ED.view === 'floor') commitMove(dx, dy); else if (ED.view === 'site') { var b = P.building(ED.s.doc, ED.sel[0]); ED.run('Moved ' + b.name, function (s) { return P.op.updateBuilding(s, b.id, { x: b.x + dx, y: b.y + dy }); }); }
      return;
    }
    (ED.view === 'site' ? SITE : ED.view === 'floor' ? TOOLS : []).forEach(function (t) { if (t && t[2].toLowerCase() === low) ED.setTool(t[0]); });
  });
  document.addEventListener('keyup', function (e) { if (e.key === ' ') space = false; });

  var TIPS = { site: 'Drag a building to move it, drag a square to resize it. Double-click to open its floors.', floor: 'Pick a tool on the left to draw. Drag devices from the list on the right onto the floor or a rack.', rack: 'Drag from the list to a U. Drag inside the rack to move. Yellow outline shows where it fits.' };
  function seen() { try { return JSON.parse(localStorage.getItem('ops-ed-tips')) || {}; } catch (e) { return {}; } }
  ED.tip = function () { var el = $('edTip'), on = !seen()[ED.view] && ED.s.doc.buildings.length; var strip = ED.view === 'rack'; el.className = on ? (strip ? 'on strip' : 'on') : ''; el.innerHTML = on ? '<span>' + TIPS[ED.view] + '</span><button type="button" data-act="tipOff">Got it</button>' : '';
    /* in the rack view nothing may lie over the lowest U */
    var h = on && strip ? el.offsetHeight : 0, msg = $('edMsg'); $('edRack').style.bottom = strip ? (45 + h) + 'px' : ''; msg.style.top = strip ? 'auto' : ''; msg.style.bottom = strip ? (53 + h) + 'px' : ''; };
  ED.acts.tipOff = function () { var s = seen(); s[ED.view] = 1; try { localStorage.setItem('ops-ed-tips', JSON.stringify(s)); } catch (e) { /* shows again */ } ED.tip(); };
})();
