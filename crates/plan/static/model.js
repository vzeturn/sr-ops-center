'use strict';
/* The plan and the devices, made ready for drawing. Any plan: buildings, floors, rooms, racks. All places in metres on the site.
   The state, the alarms and the readings come from the server (window.LIVE); what it does not say is not said here. */
(function () {
  var typeName = {};
  Object.keys(window.SEED.types).forEach(function (t) { typeName[t] = window.SEED.types[t].name; });
  typeName.blank = 'Blank panel';
  var INDOOR = { office: 1, meeting: 1, corridor: 1, server: 1 };
  function inside(p, x, y) { var i, j, c = false; for (i = 0, j = p.length - 1; i < p.length; j = i++) if ((p[i][1] > y) !== (p[j][1] > y) && x < (p[j][0] - p[i][0]) * (y - p[i][1]) / (p[j][1] - p[i][1]) + p[i][0]) c = !c; return c; }
  function box(x, y, w, d) { return [[x, y], [x + w, y], [x + w, y + d], [x, y + d]]; }
  function clock(minAgo, at) { var d = new Date(at || Date.now() - minAgo * 60000); return ('0' + d.getHours()).slice(-2) + ':' + ('0' + d.getMinutes()).slice(-2); }
  var RW = 3.2, RD = 3.6, NOROOM = '-';

  /* ---- build ---- */
  function load(doc, list) {
    var levels = {}, all = {}, places = doc.places || {}, biggest = 12;
    doc.buildings.forEach(function (b) { biggest = Math.max(biggest, Math.min(b.w, b.d)); b.floors.forEach(function (f) { levels[f.level] = 1; }); });
    levels = Object.keys(levels).map(Number).sort(function (a, b) { return a - b; });
    M.name0 = doc.name; M.LIFT = Math.max(9, Math.round(biggest * .72));
    M.buildings = doc.buildings.map(function (b) { return { id: b.id, name: b.name, short: b.short || b.name, x: b.x, y: b.y, w: b.w, d: b.d, floors: [] }; });
    M.floors = []; M.byFloor = {};
    /* far buildings first, low floors first: the painter's order */
    doc.buildings.slice().sort(function (a, b) { return ((b.y + b.d / 2) * .87 - (b.x + b.w / 2) * .5) - ((a.y + a.d / 2) * .87 - (a.x + a.w / 2) * .5); }).forEach(function (b) {
      var mb = M.building(b.id);
      b.floors.slice().sort(function (m, n) { return m.level - n.level; }).forEach(function (f) {
        var shift = function (p) { return [b.x + p[0], b.y + p[1]]; };
        var fl = { key: f.id, b: b.id, f: f.id, name: f.name, short: f.short || f.name, level: f.level, x: 0, z: levels.indexOf(f.level) * M.LIFT, x0: b.x, y0: b.y, w: b.w, d: b.d,
          outline: (b.outline && b.outline.length > 2 ? b.outline.map(shift) : box(b.x, b.y, b.w, b.d)), picture: f.picture || null,
          rooms: (f.rooms || []).map(function (r) { return { id: r.id, name: r.name, kind: r.kind, zone: INDOOR[r.kind] ? 'office' : 'shop', x: b.x + r.x, y: b.y + r.y, w: r.w, d: r.d, pts: r.pts && r.pts.length > 2 ? r.pts.map(shift) : box(b.x + r.x, b.y + r.y, r.w, r.d), free: !!(r.pts && r.pts.length > 2) }; }),
          things: (f.things || []).map(function (t) { return { id: t.id, kind: t.kind, x: b.x + t.x, y: b.y + t.y, w: t.w, d: t.d, h: t.h, turn: t.turn || 0, text: t.text || '' }; }) };
        M.floors.push(fl); M.byFloor[f.id] = fl; mb.floors.push(fl);
      });
    });
    M.devices = []; M.byId = {}; M.vms = []; M.vmById = {}; M.racks = [];
    var rackById = {}, kids = {};
    list.forEach(function (s) {
      var d = {}, k; for (k in s) d[k] = s[k];
      all[d.id] = d; d.sw = d.parent || null; d.virt = d.virt || null; d.h = Math.max(1, d.height || 1);
      if (d.type === 'vm') { d.role = d.note || ''; M.vms.push(d); M.vmById[d.id] = d; }
    });
    var stand = function (d, p) { /* on a floor: the room is the one it stands in */
      var fl = M.byFloor[p.floor]; if (!fl) return false;
      d.b = fl.b; d.f = fl.f; d.x = fl.x0 + p.x; d.y = fl.y0 + p.y;
      var cx = d.x + (d.type === 'rack' ? RW / 2 : 0), cy = d.y + (d.type === 'rack' ? RD / 2 : 0), r = fl.rooms.filter(function (q) { return inside(q.pts, cx, cy); });
      r.sort(function (m, n) { return m.w * m.d - n.w * n.d; }); d.room = r.length ? r[0].id : NOROOM; return true;
    };
    list.forEach(function (s) {
      var d = all[s.id]; if (d.type !== 'rack') return;
      d.size = d.units > 0 ? d.units : 42; d.units = []; d.side = []; d.role = d.note;
      d.kw = d.kw === undefined ? null : d.kw; d.temp = d.temp === undefined ? null : d.temp;
      if (places[d.id] && places[d.id].floor && stand(d, places[d.id])) { M.racks.push(d); rackById[d.id] = d; }
    });
    M.rackById = rackById; M.all = all;
    list.forEach(function (s) {
      var d = all[s.id], p = places[d.id]; if (d.type === 'rack' || d.type === 'vm') return;
      d.kind = d.virt ? 'Virtualization host' : (typeName[d.type] || 'Device');
      if (p && p.rack && rackById[p.rack]) {
        var r = rackById[p.rack]; d.rack = r.id; d.b = r.b; d.f = r.f; d.room = r.room; d.of = r.size; d.at = p.side || 'front'; d.u = p.u || 1;
        if (d.at === 'front') r.units.push(d); else r.side.push(d);
      } else if (p && p.floor) stand(d, p);
      M.devices.push(d); M.byId[d.id] = d;
      if (d.sw) (kids[d.sw] = kids[d.sw] || []).push(d.id);
    });
    M.kids = kids;
    M.racks.forEach(function (r) { /* empty units get a blank panel */
      var used = {}, out = r.units.slice().sort(function (a, b) { return b.u - a.u; }), u, from = 0;
      out.forEach(function (n) { for (u = n.u; u < n.u + n.h; u++) used[u] = 1; });
      for (u = 1; u <= r.size + 1; u++) { if (u <= r.size && !used[u]) { from = from || u; } else if (from) { out.push({ type: 'blank', u: from, h: u - from, of: r.size }); from = 0; } }
      r.units = out;
    });
    M.racks.sort(function (a, b) { return a.b < b.b ? -1 : a.b > b.b ? 1 : a.f < b.f ? -1 : a.f > b.f ? 1 : a.x - b.x; });
    uplinks();
  }

  /* the switch that carries most other switches is the core; each floor hangs on the switch that serves most of it */
  function uplinks() {
    var best = null, n = 0, carry = function (id) { return (M.kids[id] || []).filter(function (k) { var t = M.byId[k].type; return t === 'switch' || t === 'router' || t === 'firewall'; }).length; };
    M.devices.forEach(function (d) { if (d.type !== 'switch' || !d.f) return; var c = carry(d.id); if (c > n) { n = c; best = d; } });
    M.core = best; M.feeds = [];
    if (!best) return;
    M.floors.forEach(function (f) {
      var c = {}, top = null; M.devices.forEach(function (d) { if (d.f === f.f && !d.rack && d.sw && M.byId[d.sw]) { c[d.sw] = (c[d.sw] || 0) + 1; if (!top || c[d.sw] > c[top]) top = d.sw; } });
      if (top) M.feeds.push({ b: f.b, f: f.f, sw: top });
    });
  }

  var acked = {}, alarms = {}, open = [], STATE = { lost: 'unk', paused: 'off' };
  function minutes(at) { return Math.max(0, Math.floor((window.LIVE.at - at) / 60000)); }
  /* what the server said last: one alarm for each cause, a word for each device that is measured */
  function take() {
    alarms = {}; Object.keys(acked).forEach(function (k) { delete acked[k]; });
    open = (window.LIVE.alarms || []).map(function (a) {
      var n = (a.lost || []).length;
      alarms[a.id] = { key: a.id, sev: a.sev || 'crit', target: a.device, short: a.title, what: a.title, since: minutes(a.since), began: a.since, incident: a.incident || null,
        impact: typeof a.impact === 'string' ? a.impact : (n ? n + (n > 1 ? ' devices' : ' device') + ' behind it cannot be reached.' : ''), cause: a.cause || '', steps: a.steps || [], owner: a.owner || '', affected: a.lost || [] };
      if (a.ack) acked[a.id] = a.ack;
      return a.id;
    });
    M.alarms = alarms;
  }

  var M = {
    RW: RW, RD: RD, NOROOM: NOROOM, typeName: typeName, clock: clock, acked: acked, load: load, inside: inside,
    building: function (id) { return M.buildings.filter(function (b) { return b.id === id; })[0]; },
    floorOf: function (b, f) { return M.byFloor[f]; },
    roomOf: function (b, f, id) {
      var fl = M.byFloor[f], r = fl && fl.rooms.filter(function (q) { return q.id === id; })[0];
      return r || (fl ? { id: NOROOM, name: 'Open floor', kind: 'other', zone: 'shop', x: fl.x0, y: fl.y0, w: fl.w, d: fl.d, pts: fl.outline } : null);
    },
    roomsOf: function (f) { var fl = M.byFloor[f], r = fl.rooms.slice(); if (M.devices.concat(M.racks).some(function (d) { return d.f === f && d.room === NOROOM; })) r.push(M.roomOf(fl.b, f, NOROOM)); return r; },
    rack: function (id) { return M.rackById[id]; },
    name: function (id) { return M.all[id] ? M.all[id].name : id; },
    /* the longest part of a path that still exists in this plan */
    valid: function (p) {
      var out = [], b = p.length && M.building(p[0]); if (!b) return out; out.push(p[0]);
      var f = p.length > 1 && M.byFloor[p[1]]; if (!f || f.b !== b.id) return out; out.push(p[1]);
      if (p.length < 3 || !M.roomsOf(f.f).some(function (r) { return r.id === p[2]; })) return out; out.push(p[2]);
      if (p.length < 4) return out;
      var last = p[p.length - 1], now = M.rackById[last] ? [M.rackById[last].b, M.rackById[last].f, M.rackById[last].room, last] : M.path(last);
      return now.length ? now : out;
    },
    active: function () { var o = { crit: 0, warn: 1 }; return open.map(function (k) { return alarms[k]; }).sort(function (a, b) { return o[a.sev] - o[b.sev] || a.since - b.since; }); },
    /* open alarms that have a place on the map */
    shown: function () { return M.active().filter(function (a) { return M.path(a.target).length; }); },
    keys: function () { return open.slice(); },
    /* ok, warn, crit, unk (cut off), ack, off (maintenance), none (nobody measures it) */
    state: function (id) {
      var s = window.LIVE.state[id], i, a; s = s ? STATE[s] || s : 'none';
      for (i = 0; i < open.length; i++) { a = alarms[open[i]]; if (a.target === id) return acked[a.key] ? 'ack' : a.sev; }
      if ((s === 'ok' || s === 'none') && M.byId[id] && M.byId[id].virt) {
        var all = M.vms.filter(function (v) { return v.host === id; }).map(function (v) { return M.state(v.id); });
        if (all.indexOf('crit') >= 0) return 'crit'; if (all.indexOf('ack') >= 0) return 'ack'; if (all.indexOf('warn') >= 0) return 'warn';
      }
      return s;
    },
    /* path from the site to a thing; empty when it is not on the map */
    path: function (id) {
      var v = M.vmById[id]; if (v) { var h = v.host && M.byId[v.host] ? M.path(v.host) : []; return h.length > 4 ? h.concat([id]) : h; }
      var d = M.byId[id]; if (!d || !d.f) return [];
      return d.rack ? [d.b, d.f, d.room, d.rack, d.id] : [d.b, d.f, d.room, d.id];
    },
    place: function (d) {
      if (d.type === 'vm') return d.host ? 'On ' + M.name(d.host) : 'No host yet';
      if (!d.f) return 'Not on the map';
      if (d.rack) return M.name(d.rack) + (d.at === 'front' ? ', U' + d.u + (d.h > 1 ? '-' + (d.u + d.h - 1) : '') : ', ' + d.at + ' side');
      return M.roomOf(d.b, d.f, d.room).name;
    },
    spot: function (d) { var f = M.byFloor[d.f]; return f ? M.building(f.b).short + ' ' + f.short : ''; },
    label: function (path, i) {
      var p = path[i];
      if (i === 0) return M.building(p).name; if (i === 1) return M.byFloor[p].name; if (i === 2) return M.roomOf(path[0], path[1], p).name;
      if (i === 4) { var d = M.byId[p]; return (d.at === 'front' ? 'U' + d.u + ' ' : '') + d.name; }
      return M.name(p);
    },
    where: function (id) { var p = M.path(id); return p.length ? p.map(function (x, i) { return M.label(p, i); }).join(' / ') : 'Not on the map'; },
    /* what is known for the panel: settings and the readings of the server */
    measures: function (id) {
      var d = M.all[id], r = [['Type', d.type === 'vm' ? 'Virtual machine' : d.kind || typeName[d.type] || 'Device']];
      if (d.type === 'vm') r.push(['Runs on', d.host ? M.name(d.host) : 'No host yet']);
      if (d.maker || d.model) r.push(['Model', (d.maker + ' ' + d.model).trim()]);
      if (d.address) r.push(['Address', d.address]);
      if (d.sw && M.all[d.sw]) r.push(['Plugged into', M.name(d.sw) + (d.port ? ', port ' + d.port : '')]);
      if (d.virt) r.push(['Virtual machines', M.vms.filter(function (x) { return x.host === id; }).length + ' on ' + d.virt]);
      if (d.owner) r.push(['Owner', d.owner]);
      return r.concat((window.LIVE.read || {})[id] || []);
    },
    summary: function () {
      var c = { ok: 0, warn: 0, crit: 0, unk: 0, ack: 0, off: 0, none: 0 };
      M.devices.forEach(function (d) { c[M.state(d.id)]++; }); M.vms.forEach(function (v) { c[M.state(v.id)]++; });
      c.total = M.devices.length + M.vms.length; c.day = window.LIVE.day === undefined ? null : window.LIVE.day; c.last = window.LIVE.last || null;
      return c;
    },
    take: take
  };
  window.Model = M;
  var P = window.Plan;
  M.read = function () { load(P.doc(), P.devices()); };
  M.read(); take();
  P.on(function () { M.read(); if (M.changed) M.changed(); });
})();
