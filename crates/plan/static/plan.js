'use strict';
/* The published plan and every change to a plan. No DOM. A state is {doc, devices}; each change returns a new state. */
(function (g) {
  var TYPES = g.SEED.types, seq = 0, subs = [];
  var FULL = { server: 1, storage: 1, blade: 1, ups: 1, nvr: 1 }; /* full depth: fills front and rear */
  function copy(o) { return JSON.parse(JSON.stringify(o)); }
  function uid(p) { seq++; return p + '-' + Date.now().toString(36) + seq.toString(36); }

  /* What is published, from the server (boot.js). The editor adds its draft in sync.js. */
  var Plan = g.Plan = {
    doc: function () { return g.SEED.plan; },
    devices: function () { return g.SEED.devices; },
    published: function () { return { doc: copy(g.SEED.plan), devices: copy(g.SEED.devices) }; },
    on: function (f) { subs.push(f); },
    emit: function () { subs.forEach(function (f) { f(); }); }
  };

  /* ---- reading ---- */
  Plan.building = function (doc, id) { return doc.buildings.filter(function (b) { return b.id === id; })[0] || null; };
  Plan.floor = function (doc, fid) {
    var i, j, b;
    for (i = 0; i < doc.buildings.length; i++) { b = doc.buildings[i]; for (j = 0; j < b.floors.length; j++) if (b.floors[j].id === fid) return { b: b, f: b.floors[j], bi: i, fi: j }; }
    return null;
  };
  Plan.device = function (s, id) { var i; for (i = 0; i < s.devices.length; i++) if (s.devices[i].id === id) return s.devices[i]; return null; };
  Plan.index = function (s) { var m = {}; s.devices.forEach(function (d) { m[d.id] = d; }); return m; };
  Plan.height = function (d) { var t = TYPES[d.type] || {}; if (d.type === 'pdu' || d.type === 'rack') return 0; return d.height || t.height || 1; };
  Plan.inRack = function (s, rackId) { return Object.keys(s.doc.places).filter(function (id) { return s.doc.places[id].rack === rackId; }); };
  Plan.onFloor = function (s, fid) {
    var out = [], p = s.doc.places;
    Object.keys(p).forEach(function (id) { var q = p[id]; if (q.floor === fid || (q.rack && p[q.rack] && p[q.rack].floor === fid)) out.push(id); });
    return out;
  };
  Plan.inside = function (r, x, y) {
    if (!r.pts) return x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.d;
    var i, j, c = false, p = r.pts;
    for (i = 0, j = p.length - 1; i < p.length; j = i++) if ((p[i][1] > y) !== (p[j][1] > y) && x < (p[j][0] - p[i][0]) * (y - p[i][1]) / (p[j][1] - p[i][1]) + p[i][0]) c = !c;
    return c;
  };
  Plan.roomAt = function (floor, x, y) { var i; for (i = floor.rooms.length - 1; i >= 0; i--) if (Plan.inside(floor.rooms[i], x, y)) return floor.rooms[i]; return null; };
  Plan.where = function (s, id) {
    var p = s.doc.places[id], d = Plan.device(s, id), f, r, rp;
    if (d && d.type === 'vm') { var h = d.host && Plan.device(s, d.host); if (!h) return { on: false, text: 'No host' }; r = Plan.where(s, h.id); return { on: r.on, text: 'On ' + h.name + (r.on ? '' : ' (not on the map)'), fid: r.fid, rack: r.rack, host: h.id }; }
    if (!p) return { on: false, text: 'Not on the map' };
    if (p.rack) {
      r = Plan.device(s, p.rack); rp = s.doc.places[p.rack]; f = rp && Plan.floor(s.doc, rp.floor);
      var spot = (p.side === 'left' || p.side === 'right') ? p.side + ' side' : 'U' + p.u + (p.side === 'rear' ? ' rear' : '');
      if (!f) return { on: false, text: 'In ' + (r ? r.name : 'a rack') + ', ' + spot + ' (rack not on the map)', rack: p.rack };
      return { on: true, text: f.b.short + ' ' + f.f.short + ' · ' + r.name + ' · ' + spot, fid: f.f.id, rack: p.rack };
    }
    f = Plan.floor(s.doc, p.floor); if (!f) return { on: false, text: 'Not on the map' };
    r = Plan.roomAt(f.f, p.x, p.y);
    return { on: true, text: f.b.short + ' ' + f.f.short + ' · ' + (r ? r.name : 'outside every room'), fid: f.f.id };
  };
  /* null when it fits, else the reason in the user's words */
  Plan.fit = function (s, id, rackId, u, side) {
    var d = Plan.device(s, id), rack = Plan.device(s, rackId), t, h, units, i, o, q, oh;
    if (!d || !rack) return 'Unknown device.';
    t = TYPES[d.type];
    if (d.type === 'rack') return 'A rack does not go inside a rack.';
    if (!t.rackable) return t.name + ': does not go in a rack.';
    units = rack.units || 42; h = Plan.height(d);
    if (side === 'left' || side === 'right') {
      if (d.type !== 'pdu') return 'Only power strips go on the sides.';
      q = Plan.inRack(s, rackId).filter(function (x) { return x !== id && s.doc.places[x].side === side; })[0];
      return q ? 'The ' + side + ' side is taken by ' + Plan.device(s, q).name + '.' : null;
    }
    if (d.type === 'pdu') return 'A power strip goes on the left or right side.';
    if (u < 1 || u + h - 1 > units) return 'Does not fit: ' + h + ' U from U' + u + ', the rack has ' + units + ' U.';
    var others = Plan.inRack(s, rackId);
    for (i = 0; i < others.length; i++) {
      if (others[i] === id) continue;
      q = s.doc.places[others[i]]; o = Plan.device(s, others[i]);
      if (!o || q.side === 'left' || q.side === 'right') continue;
      if (q.side !== side && !FULL[o.type] && !FULL[d.type]) continue;
      oh = Plan.height(o);
      if (u <= q.u + oh - 1 && q.u <= u + h - 1) return 'U' + Math.max(u, q.u) + ' is taken by ' + o.name + (q.side !== side ? ' (full depth)' : '') + '.';
    }
    return null;
  };
  Plan.freeU = function (s, rackId) {
    var units = Plan.device(s, rackId).units || 42, used = {};
    Plan.inRack(s, rackId).forEach(function (id) { var q = s.doc.places[id], d = Plan.device(s, id), i; if (q.side === 'left' || q.side === 'right' || !d) return; for (i = 0; i < Plan.height(d); i++) used[q.u + i] = 1; });
    return units - Object.keys(used).length;
  };
  /* free place nearest to the wanted unit */
  Plan.slot = function (s, id, rackId, want, side) {
    var units = Plan.device(s, rackId).units || 42, k, c;
    if (Plan.device(s, id).type === 'pdu') return !Plan.fit(s, id, rackId, 1, 'left') ? { u: 1, side: 'left' } : !Plan.fit(s, id, rackId, 1, 'right') ? { u: 1, side: 'right' } : null;
    for (k = 0; k <= units; k++) for (c = 0; c < 2; c++) { var u = want + (c ? k : -k); if (!Plan.fit(s, id, rackId, u, side || 'front')) return { u: u, side: side || 'front' }; }
    return null;
  };

  /* ---- changes: each takes a state and returns a new one, or throws Error with words for the user ---- */
  var op = Plan.op = {};
  /* more than the server keeps is refused here, before it is drawn */
  function full(a, b, most, what) { if (b > most && b > a) throw new Error('There can be ' + most + ' ' + what + ' at most.'); }
  function ch(s, fn) {
    var n = copy(s); fn(n);
    full(s.doc.buildings.length, n.doc.buildings.length, 40, 'buildings on a site');
    n.doc.buildings.forEach(function (b) {
      full(0, b.floors.length, 60, 'floors in a building');
      b.floors.forEach(function (f) { full(0, f.rooms.length, 400, 'rooms on a floor'); full(0, f.things.length, 2000, 'things on a floor'); });
    });
    return n;
  }
  function box(pts) { var xs = pts.map(function (p) { return p[0]; }), ys = pts.map(function (p) { return p[1]; }), x = Math.min.apply(0, xs), y = Math.min.apply(0, ys); return { x: x, y: y, w: Math.max.apply(0, xs) - x, d: Math.max.apply(0, ys) - y }; }
  Plan.box = box;

  var LAYOUT = {
    both: [['Reception', 'office', 0, 0, 12, 11], ['Meeting 1', 'meeting', 12, 0, 10, 6], ['Open office', 'office', 22, 0, 28, 6], ['Corridor', 'corridor', 12, 6, 38, 5], ['Server room', 'server', 50, 0, 14, 11], ['Production', 'shop', 0, 11, 50, 21], ['Store', 'storage', 50, 11, 14, 21]],
    office: [['Reception', 'office', 0, 0, 16, 14], ['Meeting', 'meeting', 16, 0, 16, 14], ['Open office', 'office', 32, 0, 32, 14], ['Corridor', 'corridor', 0, 14, 64, 5], ['Offices', 'office', 0, 19, 40, 13], ['Server room', 'server', 40, 19, 12, 13], ['Storage', 'storage', 52, 19, 12, 13]],
    empty: []
  };
  function rooms(layout, w, d) {
    var r = function (v) { return Math.round(v * 2) / 2; };
    return LAYOUT[layout].map(function (a) { var x = r(a[2] * w / 64), y = r(a[3] * d / 32); return { id: uid('room'), name: a[0], kind: a[1], x: x, y: y, w: r((a[2] + a[4]) * w / 64) - x, d: r((a[3] + a[5]) * d / 32) - y, pts: null }; });
  }
  function newFloor(level) {
    var below = level <= 0, n = below ? 1 - level : level;
    return { id: uid('floor'), name: (below ? 'Basement ' : 'Floor ') + n, short: (below ? 'B' : 'F') + n, level: level, picture: null, rooms: [], things: [] };
  }
  function byLevel(b) { b.floors.sort(function (a, c) { return a.level - c.level; }); }

  /* limits; the server has the same or wider ones */
  function num(v, lo, hi, what) { if (v !== undefined && !(typeof v === 'number' && v >= lo && v <= hi)) throw new Error(what + ': ' + lo + ' to ' + hi + '.'); }
  function named(v, text) { if (v !== undefined && !String(v).trim()) throw new Error(text); }
  Plan.SPARE = .3; /* a wall may stand this far over the edge */
  /* an item inside the building: first moved, then cut */
  function within(it, b) {
    var g = Plan.SPARE, far = [b.w + g, b.d + g];
    if (it.pts) {
      var bx = box(it.pts), dx = Math.max(-g - bx.x, Math.min(0, far[0] - bx.x - bx.w)), dy = Math.max(-g - bx.y, Math.min(0, far[1] - bx.y - bx.d));
      it.pts = it.pts.map(function (q) { return [Math.max(-g, Math.min(far[0], q[0] + dx)), Math.max(-g, Math.min(far[1], q[1] + dy))]; });
      Object.assign(it, box(it.pts)); return;
    }
    it.w = Math.min(it.w, b.w + 2 * g); it.d = Math.min(it.d, b.d + 2 * g);
    it.x = Math.max(-g, Math.min(far[0] - it.w, it.x)); it.y = Math.max(-g, Math.min(far[1] - it.d, it.y));
  }
  /* walls were moved in: rooms and drawings are cut there, nothing is lost without a word */
  function shrink(n, b) {
    var lost = [], left = 0;
    b.floors.forEach(function (f) {
      Object.keys(n.doc.places).forEach(function (id) { var p = n.doc.places[id]; if (p.floor === f.id && (p.x > b.w || p.y > b.d)) lost.push(Plan.device(n, id).name); });
      f.rooms.concat(f.things).forEach(function (i) {
        if (i.x > b.w - .5 || i.y > b.d - .5) { if (i.x + i.w > b.w + Plan.SPARE || i.y + i.d > b.d + Plan.SPARE) left++; return; }
        if (i.pts) { i.pts = i.pts.map(function (q) { return [Math.min(b.w, q[0]), Math.min(b.d, q[1])]; }); Object.assign(i, box(i.pts)); return; }
        if (i.x + i.w > b.w + Plan.SPARE) i.w = b.w - i.x; if (i.y + i.d > b.d + Plan.SPARE) i.d = b.d - i.y;
      });
    });
    if (lost.length) throw new Error((lost.length === 1 ? '1 device' : lost.length + ' devices') + ' would stand outside (' + lost.slice(0, 3).join(', ') + (lost.length > 3 ? ', …' : '') + '). Move them first.');
    if (left) throw new Error((left === 1 ? '1 room or drawing' : left + ' rooms or drawings') + ' would be outside. Move or delete them first.');
  }
  op.addBuilding = function (s, o) {
    num(o.w, 4, 500, 'Width in metres'); num(o.d, 4, 500, 'Depth in metres'); num(o.floors, 1, 20, 'Floors'); num(o.x, -5000, 5000, 'Left'); num(o.y, -5000, 5000, 'Front');
    var id = uid('b');
    var n = ch(s, function (n) {
      var right = n.doc.buildings.reduce(function (m, b) { return Math.max(m, b.x + b.w); }, -16), i;
      var w = o.w || 64, d = o.d || 32, b = { id: id, name: o.name || 'Building', short: o.short || (o.name || 'B').slice(0, 4), x: o.x === undefined ? right + 16 : o.x, y: o.y || 0, w: w, d: d, outline: null, floors: [] };
      for (i = 1; i <= (o.floors || 1); i++) { var f = newFloor(i); f.rooms = rooms(o.layout || 'empty', w, d); b.floors.push(f); }
      n.doc.buildings.push(b);
    });
    n.added = id; return n;
  };
  op.updateBuilding = function (s, id, patch) {
    named(patch.name, 'A building needs a name.'); named(patch.short, 'A building needs a short name. It stands on the map.');
    num(patch.w, 4, 500, 'Width in metres'); num(patch.d, 4, 500, 'Depth in metres'); num(patch.x, -5000, 5000, 'Left'); num(patch.y, -5000, 5000, 'Front');
    return ch(s, function (n) {
      var b = Plan.building(n.doc, id), w = b.w, d = b.d; Object.assign(b, patch);
      if (b.w < w || b.d < d) { if (b.outline) b.outline = b.outline.map(function (q) { return [Math.min(b.w, q[0]), Math.min(b.d, q[1])]; }); shrink(n, b); }
    });
  };
  function reid(f) { f.rooms.forEach(function (r) { r.id = uid('room'); }); f.things.forEach(function (t) { t.id = uid('thing'); }); }
  op.duplicateBuilding = function (s, id) {
    var nid = uid('b');
    var n = ch(s, function (n) {
      var b = copy(Plan.building(n.doc, id)); b.id = nid; b.name = b.name.slice(0, 55) + ' copy'; b.short += ' 2';
      b.x = n.doc.buildings.reduce(function (m, x) { return Math.max(m, x.x + x.w); }, 0) + 16;
      b.floors.forEach(function (f) { f.id = uid('floor'); reid(f); }); n.doc.buildings.push(b);
    });
    n.added = nid; return n;
  };
  function dropFloorPlaces(n, fid) { Plan.onFloor(n, fid).forEach(function (id) { delete n.doc.places[id]; }); }
  op.deleteBuilding = function (s, id) {
    return ch(s, function (n) { Plan.building(n.doc, id).floors.forEach(function (f) { dropFloorPlaces(n, f.id); }); n.doc.buildings = n.doc.buildings.filter(function (b) { return b.id !== id; }); });
  };
  op.addFloor = function (s, bid, dir) {
    var fid;
    var n = ch(s, function (n) {
      var b = Plan.building(n.doc, bid), lv = b.floors.map(function (f) { return f.level; });
      var f = newFloor(!lv.length ? 1 : dir < 0 ? Math.min.apply(0, lv) - 1 : Math.max.apply(0, lv) + 1); fid = f.id; b.floors.push(f); byLevel(b);
    });
    n.added = fid; return n;
  };
  op.updateFloor = function (s, fid, patch) {
    named(patch.name, 'A floor needs a name.'); named(patch.short, 'A floor needs a short name. It stands on the map.');
    return ch(s, function (n) { var h = Plan.floor(n.doc, fid); Object.assign(h.f, patch); byLevel(h.b); });
  };
  op.duplicateFloor = function (s, fid) {
    var nid = uid('floor');
    var n = ch(s, function (n) {
      var h = Plan.floor(n.doc, fid), f = copy(h.f); f.id = nid; reid(f); f.name = f.name.slice(0, 55) + ' copy'; f.short += "'";
      h.b.floors.forEach(function (x) { if (x.level > h.f.level) x.level++; }); f.level = h.f.level + 1; h.b.floors.push(f); byLevel(h.b);
    });
    n.added = nid; return n;
  };
  op.moveFloor = function (s, fid, dir) {
    return ch(s, function (n) { var h = Plan.floor(n.doc, fid), o = h.b.floors[h.fi + dir], t; if (!o) return; t = o.level; o.level = h.f.level; h.f.level = t; byLevel(h.b); });
  };
  op.deleteFloor = function (s, fid) {
    return ch(s, function (n) { var h = Plan.floor(n.doc, fid); dropFloorPlaces(n, fid); h.b.floors.splice(h.fi, 1); });
  };
  /* items: {rooms: [...], things: [...]} */
  op.addItems = function (s, fid, items) {
    var ids = [];
    var n = ch(s, function (n) {
      var h = Plan.floor(n.doc, fid), f = h.f;
      ['rooms', 'things'].forEach(function (k) { (items[k] || []).forEach(function (it) { var c = copy(it); within(c, h.b); c.id = uid(k === 'rooms' ? 'room' : 'thing'); ids.push(c.id); f[k].push(c); }); });
    });
    n.added = ids; return n;
  };
  op.patchItems = function (s, fid, patches) {
    return ch(s, function (n) {
      var h = Plan.floor(n.doc, fid), f = h.f;
      f.rooms.concat(f.things).forEach(function (it) {
        var p = patches[it.id]; if (!p) return;
        if (f.rooms.indexOf(it) >= 0) named(p.name, 'A room needs a name.');
        num(p.w, .1, 500, 'Width in metres'); num(p.d, .1, 500, 'Depth in metres'); num(p.x, -5000, 5000, 'Left'); num(p.y, -5000, 5000, 'Front');
        Object.assign(it, p); if (p.x !== undefined || p.y !== undefined || p.w || p.d || p.pts) within(it, h.b);
      });
    });
  };
  op.removeItems = function (s, fid, ids) {
    var gone = {}; ids.forEach(function (i) { gone[i] = 1; });
    return ch(s, function (n) { var f = Plan.floor(n.doc, fid).f; f.rooms = f.rooms.filter(function (r) { return !gone[r.id]; }); f.things = f.things.filter(function (t) { return !gone[t.id]; }); });
  };
  op.setPicture = function (s, fid, pic) { return ch(s, function (n) { Plan.floor(n.doc, fid).f.picture = pic; }); };
  op.setOutline = function (s, bid, pts) {
    return ch(s, function (n) { var b = Plan.building(n.doc, bid); b.outline = pts; if (pts) { var bx = box(pts); b.w = Math.max(b.w, bx.x + bx.w); b.d = Math.max(b.d, bx.y + bx.d); } });
  };
  /* places: {id: place} */
  op.place = function (s, places) {
    var n = copy(s);
    Object.keys(places).forEach(function (id) {
      var p = places[id], d = Plan.device(n, id), why;
      if (!d) throw new Error('Unknown device.');
      if (d.type === 'vm') throw new Error('A virtual machine is where its host is. Change its host.');
      if (p.rack) { why = Plan.fit(n, id, p.rack, p.u, p.side); if (why) throw new Error(why); }
      else if (!Plan.floor(n.doc, p.floor)) throw new Error('Unknown floor.');
      var was = n.doc.places[id], q = copy(p);
      if (q.floor && q.turn === undefined && was && was.turn) q.turn = was.turn;
      if (q.floor) { var at = Plan.floor(n.doc, q.floor).b; num(q.x, -5000, 5000, 'Left'); num(q.y, -5000, 5000, 'Front'); q.x = Math.max(.5, Math.min(at.w - .5, q.x)); q.y = Math.max(.5, Math.min(at.d - .5, q.y)); }
      n.doc.places[id] = q;
    });
    return n;
  };
  op.takeOff = function (s, ids) { return ch(s, function (n) { ids.forEach(function (id) { delete n.doc.places[id]; }); }); };

  Plan.problem = function (s, d, id) {
    var name = String(d.name || '').trim();
    if (!name) return 'A name is needed.';
    if (!TYPES[d.type]) return 'A type is needed.';
    if (s.devices.some(function (o) { return o.id !== id && o.name.toLowerCase() === name.toLowerCase() && !(o.type === 'rack' && d.type === 'rack'); })) return 'The name ' + name + ' is already used.';
    var at = String(d.address || '').trim().toLowerCase(), before = id && Plan.device(s, id), twin;
    if (at && (!before || String(before.address || '').trim().toLowerCase() !== at)) {
      if (/[\s?#@]/.test(at)) return 'The address is an IP or a host name, tcp://host:port or http(s)://host/path, without an account, a space, "?" or "#".';
      twin = s.devices.filter(function (o) { return o.id !== id && String(o.address || '').trim().toLowerCase() === at; })[0];
      if (twin) return 'The address ' + d.address + ' is already used by ' + twin.name + '.';
    }
    if (name.length > 120) return 'The name is too long. At most 120 characters.';
    var off = function (v, lo, hi) { return v !== '' && v !== null && v !== undefined && !(+v >= lo && +v <= hi && +v % 1 === 0); };
    if (off(d.every, 10, 86400)) return 'Check every: 10 to 86400 seconds.';
    if (d.type === 'rack' ? !d.units || off(d.units, 1, 60) : off(d.units, 0, 60)) return 'A rack has 1 to 60 U.';
    if (off(d.height, 0, 60)) return 'Height: 0 to 60 U.';
    if (off(d.port, 1, 9999)) return 'Port: 1 to 9999.';
    if (d.parent && d.parent === id) return 'A device cannot hang on itself.';
    if (d.parent && d.port && s.devices.some(function (o) { return o.id !== id && o.parent === d.parent && o.port === d.port; })) return 'Port ' + d.port + ' of that switch is already used.';
    return null;
  };
  var BLANK = { maker: '', model: '', serial: '', address: '', how: 'Ping', every: '', height: 0, units: 0, host: null, virt: null, parent: null, port: null, critical: false, owner: 'IT', note: '' };
  Plan.blank = function () { return copy(BLANK); };
  op.addDevice = function (s, dev) {
    var d = Object.assign(copy(BLANK), dev); d.name = String(d.name || '').trim(); d.id = uid('dev');
    var why = Plan.problem(s, d, d.id); if (why) throw new Error(why);
    var n = ch(s, function (n) { n.devices.push(d); }); n.added = d.id; return n;
  };
  op.updateDevice = function (s, id, patch) {
    var old = Plan.device(s, id), d = Object.assign(copy(old), patch), why = Plan.problem(s, d, id), i, inside;
    if (why) throw new Error(why);
    if (d.type === 'rack') { inside = Plan.inRack(s, id); for (i = 0; i < inside.length; i++) { var o = Plan.device(s, inside[i]), q = s.doc.places[inside[i]]; if (q.u + Plan.height(o) - 1 > d.units) throw new Error('U' + (q.u + Plan.height(o) - 1) + ' is in use by ' + o.name + '. Move it first.'); } }
    var n = ch(s, function (n) {
      var t = Plan.device(n, id); Object.assign(t, d);
      var p = n.doc.places[id];
      if (p && t.type === 'vm') delete n.doc.places[id];
      if (p && p.rack && Plan.fit(n, id, p.rack, p.u, p.side)) { if (old.type !== t.type) delete n.doc.places[id]; else throw new Error(Plan.fit(n, id, p.rack, p.u, p.side)); }
    });
    return n;
  };
  op.deleteDevices = function (s, ids) {
    var gone = {}; ids.forEach(function (i) { gone[i] = 1; });
    return ch(s, function (n) {
      Object.keys(n.doc.places).forEach(function (id) { var p = n.doc.places[id]; if (gone[id] || (p.rack && gone[p.rack])) delete n.doc.places[id]; });
      n.devices = n.devices.filter(function (d) { return !gone[d.id]; });
      n.devices.forEach(function (d) { if (gone[d.host]) d.host = null; if (gone[d.parent]) { d.parent = null; d.port = null; } });
    });
  };

  /* ---- CSV: first line names the columns ---- */
  Plan.csv = function (text) {
    var rows = [], row = [], cell = '', q = false, i, c, sep;
    var first = text.split('\n')[0]; sep = first.split(';').length > first.split(',').length ? ';' : first.indexOf('\t') >= 0 ? '\t' : ',';
    for (i = 0; i < text.length; i++) {
      c = text[i];
      if (q) { if (c === '"') { if (text[i + 1] === '"') { cell += '"'; i++; } else q = false; } else cell += c; }
      else if (c === '"') q = true;
      else if (c === sep) { row.push(cell); cell = ''; }
      else if (c === '\n') { row.push(cell); rows.push(row); row = []; cell = ''; }
      else if (c !== '\r') cell += c;
    }
    if (cell || row.length) { row.push(cell); rows.push(row); }
    return rows.filter(function (r) { return r.join('').trim(); });
  };
  Plan.fromCSV = function (s, text) {
    var rows = Plan.csv(text); if (rows.length < 2) return { error: 'Put the column names in the first line, then one device per line.', rows: [] };
    var head = rows[0].map(function (h) { return h.trim().toLowerCase(); });
    if (head.indexOf('name') < 0 || head.indexOf('type') < 0) return { error: 'The columns "name" and "type" are needed.', rows: [] };
    var trial = s;
    return { error: null, rows: rows.slice(1).map(function (r, n) {
      var d = {}; head.forEach(function (h, i) { if (h in BLANK || h === 'name' || h === 'type') d[h] = (r[i] || '').trim(); });
      var t = String(d.type).toLowerCase(); var keys = Object.keys(TYPES), exact = keys.filter(function (k) { return k === t || TYPES[k].name.toLowerCase() === t; }), part = t.length > 2 ? keys.filter(function (k) { return TYPES[k].name.toLowerCase().indexOf(t) >= 0; }) : [];
      d.type = exact[0] || (part.length === 1 ? part[0] : d.type);
      var unknown = d.type && !TYPES[d.type] ? 'Type "' + d.type + '" is not known.' : '';
      ['every', 'height', 'units', 'port'].forEach(function (k) { if (d[k] !== undefined) d[k] = d[k] === '' ? BLANK[k] : Number(d[k]); });
      if (d.critical && !/^(0|1|yes|no|true|false)$/i.test(d.critical)) unknown = unknown || 'Critical is "yes" or "no".';
      if (d.critical !== undefined) d.critical = /^(1|yes|true)$/i.test(d.critical);
      if (d.how === '') delete d.how;
      if (d.type === 'rack' && !d.units) d.units = 42;
      delete d.host; delete d.parent;
      var why = unknown || null; if (!why) try { trial = op.addDevice(trial, d); } catch (e) { why = e.message; }
      return { line: n + 2, dev: d, why: why };
    }) };
  };

  /* ---- before publishing ---- */
  Plan.check = function (s) {
    var out = [], off = s.devices.filter(function (d) { return d.type !== 'vm' && !Plan.where(s, d.id).on; }), outside = [], over = [], noname = [];
    s.devices.forEach(function (d) { var p = s.doc.places[d.id]; if (p && p.floor) { var h = Plan.floor(s.doc, p.floor); if (h && !Plan.roomAt(h.f, p.x, p.y)) outside.push(d.name); } if (d.type === 'rack' && !String(d.name).trim()) noname.push(d.id); });
    s.doc.buildings.forEach(function (b) { b.floors.forEach(function (f) { var i, j; for (i = 0; i < f.rooms.length; i++) for (j = i + 1; j < f.rooms.length; j++) { var a = f.rooms[i], c = f.rooms[j]; if (a.pts || c.pts) continue; if (Math.min(a.x + a.w, c.x + c.w) - Math.max(a.x, c.x) > .05 && Math.min(a.y + a.d, c.y + c.d) - Math.max(a.y, c.y) > .05) over.push(b.short + ' ' + f.short + ': ' + a.name + ' and ' + c.name); } }); });
    var some = function (a) { return a.slice(0, 5).join(', ') + (a.length > 5 ? ' and ' + (a.length - 5) + ' more' : ''); };
    out.push({ ok: !off.length, text: off.length ? 'Not on the map: ' + off.length + ' (' + some(off.map(function (d) { return d.name; })) + ')' : 'Every device is on the map' });
    out.push({ ok: !outside.length, text: outside.length ? 'Outside every room: ' + outside.length + ' (' + some(outside) + ')' : 'Every device on a floor is in a room' });
    out.push({ ok: !over.length, text: over.length ? 'Rooms that overlap: ' + some(over) : 'No rooms overlap' });
    out.push({ ok: !noname.length, text: noname.length ? 'Racks without a name: ' + noname.length : 'Every rack has a name' });
    return out;
  };
  Plan.diff = function (a, b) {
    var out = [], J = JSON.stringify;
    var flat = function (s, kind) { var m = {}; s.doc.buildings.forEach(function (bd) { if (kind === 'Buildings') m[bd.id] = { n: bd.name, v: J([bd.name, bd.short, bd.x, bd.y, bd.w, bd.d, bd.outline]) }; bd.floors.forEach(function (f) { if (kind === 'Floors') m[f.id] = { n: bd.short + ' ' + f.name, v: J([f.name, f.short, f.level, f.picture]) }; if (kind === 'Rooms' || kind === 'Drawing items') (kind === 'Rooms' ? f.rooms : f.things).forEach(function (r) { m[r.id] = { n: bd.short + ' ' + f.short + ' ' + (r.name || r.kind), v: J(r) }; }); }); }); if (kind === 'Devices') s.devices.forEach(function (d) { m[d.id] = { n: d.name, v: J(d) }; }); if (kind === 'Positions') Object.keys(s.doc.places).forEach(function (id) { var d = Plan.device(s, id); m[id] = { n: d ? d.name : id, v: J(s.doc.places[id]) }; }); return m; };
    ['Buildings', 'Floors', 'Rooms', 'Drawing items', 'Devices', 'Positions'].forEach(function (k) {
      var x = flat(a, k), y = flat(b, k), add = [], chg = [], del = [];
      Object.keys(y).forEach(function (i) { if (!x[i]) add.push(y[i].n); else if (x[i].v !== y[i].v) chg.push(y[i].n); });
      Object.keys(x).forEach(function (i) { if (!y[i]) del.push(x[i].n); });
      var words = k === 'Positions' ? ['set', 'moved', 'taken off the map'] : k === 'Devices' ? ['registered', 'changed', 'deleted'] : ['added', 'changed', 'removed'];
      [add, chg, del].forEach(function (l, i) { if (l.length) out.push((k === 'Positions' ? 'Devices' : k === 'Devices' ? 'Device list:' : k) + ' ' + (k === 'Positions' && !i ? 'placed on the map' : words[i]) + ': ' + l.length + ' (' + l.slice(0, 4).join(', ') + (l.length > 4 ? ', …' : '') + ')'); });
    });
    return out;
  };
})(typeof window !== 'undefined' ? window : globalThis);
