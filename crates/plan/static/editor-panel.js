'use strict';
/* Right side: the device lists, and the properties of what is selected. */
(function () {
  var ED = window.ED; if (!ED) return;
  var P = window.Plan, T = window.SEED.types, esc = ED.esc, num = ED.num, $ = ED.$, field = ED.field;
  var q = '', only = '', KINDS = { office: 'Office', shop: 'Shopfloor', server: 'Server room', corridor: 'Corridor', meeting: 'Meeting', storage: 'Storage', other: 'Other' };
  var THING = { machine: 'Machine', line: 'Line', shelf: 'Shelf', desk: 'Desk', wall: 'Wall', door: 'Door', stairs: 'Stairs', lift: 'Lift', label: 'Label' };
  var btn = function (act, text, extra, cls) { return '<button type="button" data-act="' + act + '" class="' + (cls || '') + '" ' + (extra || '') + '>' + text + '</button>'; };
  var opt = function (v, t, cur) { return '<option value="' + esc(v) + '"' + (String(v) === String(cur) ? ' selected' : '') + '>' + esc(t) + '</option>'; };
  var natural = function (a, b) { return a.name.localeCompare(b.name, undefined, { numeric: true }); };

  function hit(d) { return !q || [d.name, d.address, T[d.type].name, d.maker, d.model, d.serial].join(' ').toLowerCase().indexOf(q) >= 0; }
  function row(d, sub, jump) {
    var armed = ED.armed.indexOf(d.id) >= 0 || ED.sel.indexOf(d.id) >= 0;
    return '<li><button type="button" class="drow" data-act="' + (jump ? 'jump' : 'pick') + '" data-id="' + esc(d.id) + '"' + (jump ? '' : ' data-drag="1"') + ' aria-pressed="' + armed + '">' + ED.icon(d.type) + '<span><b>' + esc(d.name) + '</b><small>' + esc(sub) + '</small></span>' + (jump ? '<i>Go</i>' : '') + '</button></li>';
  }
  function sub(d) { return [T[d.type].name, [d.maker, d.model].join(' ').trim(), d.address].filter(Boolean).join(' · '); }
  function split() {
    var all = ED.s.devices, off = [], here = [], other = [];
    var onIt = {}; if (ED.view !== 'site' && ED.fid) P.onFloor(ED.s, ED.fid).forEach(function (id) { onIt[id] = 1; });
    all.forEach(function (d) {
      if (d.type !== 'vm' && !P.where(ED.s, d.id).on && !(ED.s.doc.places[d.id])) off.push(d);
      else if (onIt[d.id]) here.push(d);
      else other.push(d);
    });
    return { off: off.sort(natural), here: here.sort(natural), other: other.sort(natural) };
  }
  function lists() {
    var s = split(), f = function (d) { return hit(d) && (!only || d.type === only); };
    var off = s.off.filter(f), here = s.here.filter(f), other = s.other.filter(f);
    var h = '<section data-drop="off"><h3>Not on the map (' + off.length + ')</h3><ul>' + (off.map(function (d) { return row(d, sub(d)); }).join('') || '<li class="none">' + (q || only ? 'Nothing matches here.' : 'Every device has a place.') + '</li>') + '</ul></section>';
    if (ED.view !== 'site') h += '<section><h3>On this floor (' + here.length + ')</h3><ul>' + (here.map(function (d) { var p = ED.s.doc.places[d.id]; return row(d, p && p.rack ? P.device(ED.s, p.rack).name + ' · ' + (p.side === 'left' || p.side === 'right' ? p.side + ' side' : 'U' + p.u) : sub(d)); }).join('') || '<li class="none">' + (q || only ? 'Nothing matches here.' : 'No devices on this floor yet.') + '</li>') + '</ul></section>';
    if (q || only || ED.view === 'site') h += '<section><h3>Elsewhere (' + other.length + ')</h3><ul>' + other.slice(0, 60).map(function (d) { return row(d, P.where(ED.s, d.id).text, true); }).join('') + (other.length > 60 ? '<li class="none">' + (other.length - 60) + ' more. Search to narrow.</li>' : '') + '</ul></section>';
    return h;
  }
  function devicesTab() {
    var count = {}, s = split(); s.off.concat(ED.view === 'site' ? [] : s.here).forEach(function (d) { count[d.type] = (count[d.type] || 0) + 1; });
    if (only && !count[only]) count[only] = 0;
    var chips = Object.keys(T).filter(function (k) { return count[k] !== undefined; }).map(function (k) { return '<button type="button" class="chip" data-act="only" data-type="' + k + '" aria-pressed="' + (only === k) + '" title="' + esc(T[k].name) + '" aria-label="' + esc(T[k].name) + ', ' + count[k] + '">' + ED.icon(k) + '<span>' + count[k] + '</span></button>'; }).join('');
    return '<div class="find"><input type="search" id="edFind" placeholder="Name, address, type, maker" aria-label="Find a device" value="' + esc(q) + '"><div class="chips">' + chips + '</div>' + (only ? '<p class="sub">Only: ' + esc(T[only].name) + '</p>' : '') + '</div><div id="edLists">' + lists() + '</div><div class="panelfoot">' + btn('newDevice', 'Register a device') + '</div>';
  }
  ED.acts.only = function (el) { var t = el.getAttribute('data-type'); only = only === t ? '' : t; ED.panel(); };
  ED.acts.tab = function (el) { ED.tab = el.getAttribute('data-tab'); ED.panel(); };
  document.addEventListener('input', function (e) { if (e.target.id === 'edFind') { q = e.target.value.trim().toLowerCase(); $('edLists').innerHTML = lists(); } });
  ED.acts.jump = function (el) { ED.jump(el.getAttribute('data-id')); };

  /* click: choose, then click the place. Keyboard Enter: put it in the middle. */
  ED.acts.pick = function (el, e) {
    var id = el.getAttribute('data-id'), byKey = e.detail === 0, on = !!ED.s.doc.places[id];
    if (on) { ED.armed = []; ED.sel = [id]; ED.tab = 'props'; var p = ED.s.doc.places[id]; ED.draw(); ED.panel(); ED.rack(); if (p.floor && ED.view === 'floor') ED.centre(p.x, p.y); return; }
    var i = ED.armed.indexOf(id);
    if (e.shiftKey || e.ctrlKey || e.metaKey) { if (i >= 0) ED.armed.splice(i, 1); else ED.armed.push(id); }
    else ED.armed = i >= 0 && ED.armed.length === 1 ? [] : [id];
    if (ED.view === 'site') { ED.say('Open a floor first, then place the device.'); ED.armed = []; return; }
    if (byKey && ED.armed.length) {
      if (ED.view === 'rack') { ED.intoRack(ED.armed, ED.racks[0]); return; }
      var h = P.floor(ED.s.doc, ED.fid); ED.placeAt(ED.armed, h.b.w / 2, h.b.d / 2); return;
    }
    ED.cursor = null; ED.sel = []; ED.toolbar(); ED.draw(); ED.panel(); ED.rack();
  };

  /* drag from the list or from a rack */
  ED.dragDevices = function (ids, e, grab) {
    var start = { x: e.clientX, y: e.clientY }, on = false, g = $('edGhost'), roll = 0, last = null;
    /* near the top or the bottom a long rack moves by itself */
    var timer = setInterval(function () { if (!roll || !last) return; var r = $('edRack'), was = r.scrollTop; r.scrollTop += roll; if (r.scrollTop !== was) move(last); }, 30);
    function move(ev) {
      if (!on && Math.hypot(ev.clientX - start.x, ev.clientY - start.y) < 6) return;
      if (!on) { on = true; g.innerHTML = ED.icon(P.device(ED.s, ids[0]).type) + '<b>' + esc(P.device(ED.s, ids[0]).name) + (ids.length > 1 ? ' + ' + (ids.length - 1) : '') + '</b><small></small>'; g.className = 'on'; }
      g.style.left = (ev.clientX + 14) + 'px'; g.style.top = (ev.clientY + 10) + 'px';
      var under = document.elementFromPoint(ev.clientX, ev.clientY), note = '', rb = $('edRack').getBoundingClientRect(); last = ev;
      roll = ED.view !== 'rack' || ev.clientX < rb.left || ev.clientX > rb.right ? 0 : ev.clientY < rb.top + 44 ? -12 : ev.clientY > rb.bottom - 44 ? 12 : 0;
      ED.cursor = null;
      if (under && under.closest('#edSvg') && ED.view === 'floor') { ED.armed = ids.slice(); ED.cursor = ED.world(ev); }
      else ED.armed = [];
      if (ED.view === 'floor') ED.redraw();
      if (ED.view === 'rack') note = ED.rackHover(ids, under, grab || 0) || '';
      if (under && under.closest('[data-drop=off]') && ED.s.doc.places[ids[0]]) note = 'Take off the map';
      g.querySelector('small').textContent = note;
    }
    function up(ev) {
      clearInterval(timer); ED.dragStop = null;
      document.removeEventListener('pointermove', move); document.removeEventListener('pointerup', up); document.removeEventListener('pointercancel', up);
      if (!on) return;
      g.className = ''; ED.armed = []; ED.cursor = null;
      ED.justDragged = Date.now();
      var under = ev.type === 'pointerup' && document.elementFromPoint(ev.clientX, ev.clientY);
      if (under && under.closest('#edSvg') && ED.view === 'floor') { var w = ED.world(ev); ED.placeAt(ids, w.x, w.y); }
      else if (under && under.closest('[data-drop=off]') && ED.s.doc.places[ids[0]]) ED.takeOff(ids);
      else if (ED.view === 'rack' && under) ED.rackDrop(ids, under, grab || 0);
      ED.render();
    }
    document.addEventListener('pointermove', move); document.addEventListener('pointerup', up); document.addEventListener('pointercancel', up);
    ED.dragStop = function () { up({ type: 'stop' }); ED.say('Nothing moved.'); };
  };
  document.addEventListener('pointerdown', function (e) {
    var el = e.target.closest('[data-drag]'); if (!el || e.button) return;
    var id = el.getAttribute('data-id'), ids = ED.armed.indexOf(id) >= 0 ? ED.armed.slice() : [id];
    ED.dragDevices(ids, e, 0);
  });
  document.addEventListener('click', function (e) { if (ED.justDragged && Date.now() - ED.justDragged < 100) { e.stopPropagation(); e.preventDefault(); } }, true);

  ED.takeOff = function (ids) {
    var name = ids.length === 1 ? P.device(ED.s, ids[0]).name : ids.length + ' devices';
    if (ED.run('Took ' + name + ' off the map', function (s) { return P.op.takeOff(s, ids); })) ED.say(name + ' taken off the map. Settings are kept.', '', ['undo', 'Undo']);
  };
  ED.acts.off = function () { ED.takeOff(ED.sel.filter(function (id) { return ED.s.doc.places[id]; })); };

  /* ---- properties ---- */
  function nfield(label, name, v, step, extra) { return '<label>' + label + '<input type="number" name="' + name + '" value="' + v + '" step="' + (step || 0.5) + '" data-chg="prop" ' + (extra || '') + '></label>'; }
  function tfield(label, name, v, max) { return '<label>' + label + '<input type="text" name="' + name + '" value="' + esc(v) + '" maxlength="' + (max || 60) + '" data-chg="prop"></label>'; }
  function floorOrder(b) {
    return '<ul class="floors">' + b.floors.slice().reverse().map(function (f) { var i = b.floors.indexOf(f); return '<li><button type="button" class="grow" data-act="floor" data-id="' + f.id + '"><b>' + esc(f.short) + '</b> ' + esc(f.name) + '</button>' + btn('fmove', '&#8593;', 'data-id="' + f.id + '" data-dir="1" title="Move up" aria-label="Move ' + esc(f.name) + ' up"' + (i === b.floors.length - 1 ? ' disabled' : '')) + btn('fmove', '&#8595;', 'data-id="' + f.id + '" data-dir="-1" title="Move down" aria-label="Move ' + esc(f.name) + ' down"' + (i === 0 ? ' disabled' : '')) + '</li>'; }).join('') + '</ul>';
  }
  function buildingProps(b) {
    return '<h2>Building</h2><div class="props">' + tfield('Name', 'name', b.name) + tfield('Short name', 'short', b.short, 8) + '<div class="grid2">' + nfield('Left (m)', 'x', b.x, 1) + nfield('Front (m)', 'y', b.y, 1) + nfield('Width (m)', 'w', b.w, .5, 'min="4"') + nfield('Depth (m)', 'd', b.d, .5, 'min="4"') + '</div></div>' +
      '<h3>Floors (' + b.floors.length + ')</h3>' + (b.floors.length ? floorOrder(b) : '<p class="sub">No floors yet.</p>') + '<div class="acts">' + btn('addF', '+ Floor above', 'data-id="' + b.id + '" data-dir="1"') + btn('addF', '+ Basement', 'data-id="' + b.id + '" data-dir="-1"') + btn('bdup', 'Duplicate building') + btn('bdel', 'Delete building', '', 'danger') + '</div>';
  }
  function floorProps(h) {
    var f = h.f, b = h.b, p = f.picture;
    return '<h2>Floor</h2><div class="props">' + tfield('Name', 'name', f.name) + tfield('Short name', 'short', f.short, 8) + '<div class="grid2">' + nfield('Building width (m)', 'bw', b.w, .5, 'min="4"') + nfield('Building depth (m)', 'bd', b.d, .5, 'min="4"') + '</div></div>' +
      '<h3>Outline</h3><div class="acts">' + btn('outline', 'Draw free shape') + (b.outline ? btn('rectOutline', 'Back to rectangle') : '') + '</div><p class="sub">The outline is the same on every floor of the building.</p>' +
      '<h3>Floor picture</h3>' + (p ? '<div class="props"><div class="grid2">' + nfield('Left (m)', 'px', p.x) + nfield('Front (m)', 'py', p.y) + nfield('Width (m)', 'pw', Math.round(p.w * 100) / 100, .1, 'min="1"') + '</div><label>Opacity<input type="range" name="po" min="0.1" max="1" step="0.05" value="' + p.opacity + '" data-chg="prop"></label></div><div class="acts">' + btn('calib', 'Set the scale') + btn('unpic', 'Take picture away') + '</div>' : '<label class="file">Choose a picture to draw over<input type="file" accept="image/*" data-chg="picture"></label>') +
      '<h3>This floor</h3><div class="acts">' + btn('fdup', 'Duplicate with layout') + btn('fmove', 'Move up', 'data-id="' + f.id + '" data-dir="1"' + (h.fi === b.floors.length - 1 ? ' disabled' : '')) + btn('fmove', 'Move down', 'data-id="' + f.id + '" data-dir="-1"' + (h.fi === 0 ? ' disabled' : '')) + btn('fdel', 'Delete floor', '', 'danger') + '</div>';
  }
  function itemProps(it, isRoom) {
    var h = '<h2>' + (isRoom ? 'Room' : THING[it.kind]) + '</h2><div class="props">';
    if (isRoom) h += tfield('Name', 'name', it.name) + '<label>Kind<select name="kind" data-chg="prop">' + Object.keys(KINDS).map(function (k) { return opt(k, KINDS[k], it.kind); }).join('') + '</select></label>';
    else h += tfield(it.kind === 'label' ? 'Text' : 'Text on it (optional)', 'text', it.text);
    h += '<div class="grid2">' + nfield('Left (m)', 'x', it.x, .5) + nfield('Front (m)', 'y', it.y, .5) + nfield('Width (m)', 'w', it.w, .1, 'min="0.2"' + (it.pts ? ' disabled' : '')) + nfield('Depth (m)', 'd', it.d, .1, 'min="0.2"' + (it.pts ? ' disabled' : '')) + '</div>';
    if (isRoom) h += '<p class="sub">' + (it.pts ? 'Free shape. Drag a corner to change it.' : 'Area ' + Math.round(it.w * it.d) + ' m²') + '</p>';
    h += '</div><div class="acts">' + btn('turn', 'Turn 90° (Q)') + (it.kind === 'door' && !isRoom ? btn('swing', 'Swing other way') : '') + btn('dup', 'Duplicate') + btn('del', 'Delete', '', 'danger') + '</div>';
    return h;
  }
  function deviceProps(d) {
    var p = ED.s.doc.places[d.id], w = P.where(ED.s, d.id), h = '<h2 class="dh">' + ED.icon(d.type) + '<span>' + esc(d.name) + '</span></h2><dl><dt>Type</dt><dd>' + esc(T[d.type].name) + '</dd><dt>Maker, model</dt><dd>' + esc([d.maker, d.model].join(' ').trim() || '—') + '</dd><dt>Address</dt><dd>' + esc(d.address || '—') + '</dd><dt>Watched by</dt><dd>' + esc(d.how) + '</dd><dt>Where</dt><dd>' + esc(w.text) + '</dd></dl>';
    if (p && p.rack) {
      var zero = p.side === 'left' || p.side === 'right';
      h += '<div class="props"><div class="grid2">' + (zero ? '' : nfield('Unit (lowest)', 'u', p.u, 1, 'min="1"')) + '<label>Side<select name="side" data-chg="prop">' + (d.type === 'pdu' ? ['left', 'right'] : ['front', 'rear']).map(function (x) { return opt(x, x, p.side); }).join('') + '</select></label></div></div>';
    }
    if (d.type === 'rack') h += '<div class="props">' + nfield('Units (U)', 'units', d.units || 42, 1, 'min="1" max="60"') + '</div><p class="sub">' + P.freeU(ED.s, d.id) + ' U free</p>';
    if (d.type === 'rack' && p && p.floor) h += '<div class="props"><label>Front door faces<select data-chg="rackFront" data-id="' + esc(d.id) + '">' + [[0, 'Front of the building'], [90, 'Left'], [180, 'Back'], [270, 'Right']].map(function (x) { return opt(x[0], x[1], p.turn || 0); }).join('') + '</select></label></div><div class="acts">' + btn('turn', 'Turn 90° (Q)') + '</div>';
    var vms = ED.s.devices.filter(function (v) { return v.type === 'vm' && v.host === d.id; }).sort(natural);
    if (d.type === 'server' || d.type === 'blade' || vms.length) {
      var hosts = ED.s.devices.filter(function (x) { return x.type === 'server' || x.type === 'blade'; }).sort(natural);
      h += '<h3>Virtual machines (' + vms.length + ')</h3><ul class="vms">' + (vms.map(function (v) { return '<li><span>' + ED.icon('vm') + esc(v.name) + '</span><select aria-label="Host of ' + esc(v.name) + '" data-chg="host" data-id="' + esc(v.id) + '">' + hosts.map(function (x) { return opt(x.id, x.name, v.host); }).join('') + '</select></li>'; }).join('') || '<li class="none">None on this host.</li>') + '</ul>';
    }
    h += '<div class="acts">';
    if (d.type === 'rack' && p) h += btn('rack', 'Open rack', 'data-id="' + esc(d.id) + '"', 'primary');
    if (d.type !== 'vm') h += btn('moveTo', p ? 'Move to…' : 'Place on map…', 'data-id="' + esc(d.id) + '"');
    if (p) h += btn('off', 'Take off the map');
    return h + btn('editDev', 'Settings', 'data-id="' + esc(d.id) + '"') + '</div>';
  }
  function props() {
    if (ED.sel.length > 1) {
      var devs = ED.sel.filter(function (i) { return P.device(ED.s, i); }).length, its = ED.sel.length - devs;
      return '<h2>' + ED.sel.length + ' selected</h2><p class="sub">' + its + ' drawing items, ' + devs + ' devices.</p>' + (its > 1 ? '<h3>Line up</h3><div class="acts">' + btn('align', 'Left', 'data-to="left"') + btn('align', 'Right', 'data-to="right"') + btn('align', 'Back', 'data-to="back"') + btn('align', 'Front', 'data-to="front"') + '</div>' : '') + '<div class="acts">' + (its ? btn('turn', 'Turn 90° (Q)') + btn('dup', 'Duplicate') : '') + (devs ? btn('off', 'Take off the map') : '') + btn('del', its ? 'Delete' : 'Remove from map', '', 'danger') + '</div>';
    }
    var id = ED.sel[0], kind = id && ED.kindOf(id), h = ED.view !== 'site' && P.floor(ED.s.doc, ED.fid);
    if (kind === 'device') return deviceProps(P.device(ED.s, id));
    if (kind === 'building') return buildingProps(P.building(ED.s.doc, id));
    if (h && kind) { var room = h.f.rooms.filter(function (r) { return r.id === id; })[0]; return itemProps(room || h.f.things.filter(function (t) { return t.id === id; })[0], !!room); }
    if (ED.view === 'rack') return '<h2>Rack view</h2><p class="sub">Choose a device in the rack to see it here.</p>';
    if (h) return floorProps(h);
    return '<h2>Site</h2><p class="sub">' + ED.s.doc.buildings.length + ' buildings. Select one to change it.</p><div class="acts">' + btn('addB', '+ Add building') + '</div>';
  }
  ED.panel = function () {
    var el = $('edPanel'), top = el.scrollTop, lt = $('edLists'), st = lt ? lt.scrollTop : 0, was = document.activeElement;
    var key = was && el.contains(was) ? (was.id ? '#' + was.id : was.getAttribute('data-id') ? '[data-id="' + was.getAttribute('data-id') + '"]' : was.name ? '[name="' + was.name + '"]' : '') : '';
    $('edTabs').innerHTML = [['devices', 'Devices'], ['props', 'Properties']].map(function (t) { return '<button type="button" role="tab" data-act="tab" data-tab="' + t[0] + '" aria-selected="' + (ED.tab === t[0]) + '">' + t[1] + '</button>'; }).join('');
    el.className = ED.tab; el.innerHTML = ED.tab === 'devices' ? devicesTab() : props(); el.scrollTop = top;
    if ($('edLists')) $('edLists').scrollTop = st;
    if (key) { var back = el.querySelector(key); if (back) back.focus({ preventScroll: true }); }
  };

  ED.changes.prop = function (el) {
    var k = el.name, v = el.type === 'number' || el.type === 'range' ? parseFloat(el.value) : el.value, id = ED.sel[0], kind = id && ED.kindOf(id), h = ED.view !== 'site' && P.floor(ED.s.doc, ED.fid), patch = {};
    if (v !== v) { ED.say('Write a number.', 'bad'); ED.panel(); return; }
    if (typeof v === 'string') v = v.trim();
    patch[k] = v;
    var ok = true;
    if (kind === 'building') ok = ED.run('Changed ' + P.building(ED.s.doc, id).name, function (s) { return P.op.updateBuilding(s, id, patch); });
    else if (kind === 'device') {
      var d = P.device(ED.s, id), p = ED.s.doc.places[id];
      if (k === 'units') ok = ED.run('Changed units of ' + d.name, function (s) { return P.op.updateDevice(s, id, patch); });
      else { var np = Object.assign({}, p, patch), o = {}; o[id] = np; ok = ED.run('Moved ' + d.name, function (s) { return P.op.place(s, o); }); }
    } else if (kind) {
      var far = k === 'x' || k === 'w' ? h.b.w : h.b.d;
      if ((k === 'w' || k === 'd') && !(v >= .1 && v <= far + 2 * P.SPARE)) { ED.say('From 0.1 m to ' + far + ' m, the size of the building.', 'bad'); ED.panel(); return; }
      if ((k === 'x' || k === 'y') && !(v >= -P.SPARE && v <= far)) { ED.say('That is outside the building: 0 to ' + far + ' m.', 'bad'); ED.panel(); return; }
      var it = h.f.rooms.concat(h.f.things).filter(function (i) { return i.id === id; })[0], one = {};
      if (it.pts && (k === 'x' || k === 'y')) patch.pts = it.pts.map(function (q2) { return [q2[0] + (k === 'x' ? v - it.x : 0), q2[1] + (k === 'y' ? v - it.y : 0)]; });
      one[id] = patch; ok = ED.run('Changed ' + (it.name || it.kind), function (s) { return P.op.patchItems(s, ED.fid, one); });
    } else if (h) {
      if (k === 'name' || k === 'short') ok = ED.run('Renamed floor', function (s) { return P.op.updateFloor(s, ED.fid, patch); });
      else if (k === 'bw' || k === 'bd') ok = ED.run('Resized ' + h.b.name, function (s) { return P.op.updateBuilding(s, h.b.id, k === 'bw' ? { w: v } : { d: v }); });
      else {
        var pic = Object.assign({}, h.f.picture);
        if (k === 'px') pic.x = v; else if (k === 'py') pic.y = v; else if (k === 'po') pic.opacity = v; else { pic.d = pic.d * v / pic.w; pic.w = v; }
        ok = ED.run('Changed floor picture', function (s) { return P.op.setPicture(s, ED.fid, pic); });
      }
    }
    if (!ok) ED.panel();
  };
  ED.changes.host = function (el) {
    var id = el.getAttribute('data-id'), host = el.value, v = P.device(ED.s, id), hn = P.device(ED.s, host).name;
    ED.run('Moved ' + v.name + ' to host ' + hn, function (s) { return P.op.updateDevice(s, id, { host: host }); }) && ED.say(v.name + ' now runs on ' + hn + '.', 'good', ['undo', 'Undo']);
  };
  ED.changes.picture = function (el) {
    var file = el.files && el.files[0]; if (!file) return;
    if (!/^image\//.test(file.type)) { ED.say('That is not a picture.', 'bad'); return; }
    createImageBitmap(file).then(function (img) {
      var k = Math.min(1, 1600 / Math.max(img.width, img.height)), c = document.createElement('canvas'), h = P.floor(ED.s.doc, ED.fid);
      c.width = Math.max(1, Math.round(img.width * k)); c.height = Math.max(1, Math.round(img.height * k)); c.getContext('2d').drawImage(img, 0, 0, c.width, c.height);
      return P.sendPicture(c.toDataURL('image/jpeg', .7).split(',')[1]).then(function (a) {
        var pic = { src: a.src, x: 0, y: 0, w: h.b.w, d: h.b.w * c.height / c.width, opacity: .6 };
        ED.run('Added a floor picture', function (s) { return P.op.setPicture(s, h.f.id, pic); }) && ED.say('Picture added. Use "Set the scale" to size it.', 'good');
      });
    }).catch(function (e) { ED.say(e.status ? e.message : 'The picture could not be read. Choose a PNG or JPEG file.', 'bad'); });
  };
  ED.acts.calib = function () { ED.setTool('select'); ED.cal = []; ED.sel = []; ED.toolbar(); ED.draw(); };
  ED.calibrate = function () {
    var a = ED.cal[0], b = ED.cal[1], len = Math.hypot(a.x - b.x, a.y - b.y); ED.cal = null;
    if (len < .1) { ED.say('The two points are too close. Try again.', 'bad'); ED.toolbar(); return; }
    ED.ask({ title: 'This line is … metres', ok: 'Set scale', body: field('Length in metres', 'm', Math.round(len * 10) / 10, 'number', 'min="0.1" step="0.01" required'), run: function (f) {
      var m = parseFloat(f.elements.m.value); if (!(m > 0)) return 'Write a length above 0.';
      var k = m / len, p = Object.assign({}, P.floor(ED.s.doc, ED.fid).f.picture);
      p.x = a.x - (a.x - p.x) * k; p.y = a.y - (a.y - p.y) * k; p.w *= k; p.d *= k;
      ED.run('Scaled the floor picture', function (s) { return P.op.setPicture(s, ED.fid, p); });
    } });
    ED.toolbar(); ED.draw();
  };
  ED.acts.unpic = function () { ED.run('Took the floor picture away', function (s) { return P.op.setPicture(s, ED.fid, null); }); };
  ED.acts.outline = function () { ED.setTool('select'); ED.polyFor = true; ED.poly = null; ED.sel = []; ED.toolbar(); ED.draw(); };
  ED.acts.rectOutline = function () { ED.run('Changed the floor outline', function (s) { return P.op.setOutline(s, ED.bid, null); }); };
  ED.acts.turn = function () { ED.turn(); };
  ED.changes.rackFront = function (el) { ED.turnRack(el.getAttribute('data-id'), +el.value); };
  ED.acts.dup = function () { ED.duplicate(); };
  ED.acts.del = function () { ED.remove(); };
  ED.acts.swing = function () { var id = ED.sel[0], t = P.floor(ED.s.doc, ED.fid).f.things.filter(function (x) { return x.id === id; })[0], o = {}; o[id] = { turn: ((t.turn || 0) + 180) % 360 }; ED.run('Changed a door', function (s) { return P.op.patchItems(s, ED.fid, o); }); };
  ED.acts.align = function (el) {
    var to = el.getAttribute('data-to'), f = P.floor(ED.s.doc, ED.fid).f, l = f.rooms.concat(f.things).filter(function (i) { return ED.sel.indexOf(i.id) >= 0; }), o = {};
    var ref = to === 'left' ? Math.min.apply(0, l.map(function (i) { return i.x; })) : to === 'right' ? Math.max.apply(0, l.map(function (i) { return i.x + i.w; })) : to === 'front' ? Math.min.apply(0, l.map(function (i) { return i.y; })) : Math.max.apply(0, l.map(function (i) { return i.y + i.d; }));
    l.forEach(function (i) { var x = to === 'left' ? ref : to === 'right' ? ref - i.w : i.x, y = to === 'front' ? ref : to === 'back' ? ref - i.d : i.y, p = { x: x, y: y }; if (i.pts) p.pts = i.pts.map(function (q2) { return [q2[0] + x - i.x, q2[1] + y - i.y]; }); o[i.id] = p; });
    ED.run('Lined up ' + l.length, function (s) { return P.op.patchItems(s, ED.fid, o); });
  };
  ED.acts.bdup = function () { ED.duplicate(); };
  ED.acts.bdel = function () { ED.delBuilding(ED.sel[0]); };
  ED.acts.fdel = function () { ED.delFloor(ED.fid); };
  ED.acts.fdup = function () { var h = P.floor(ED.s.doc, ED.fid); if (ED.run('Duplicated floor ' + h.f.name, function (s) { return P.op.duplicateFloor(s, ED.fid); })) { ED.go('floor', ED.added); ED.say('Floor copied with its layout. Devices are not copied.', 'good', ['undo', 'Undo']); } };
  ED.acts.fmove = function (el) { var fid = el.getAttribute('data-id'), dir = +el.getAttribute('data-dir'), h = P.floor(ED.s.doc, fid); ED.run('Moved ' + h.f.name + (dir > 0 ? ' up' : ' down'), function (s) { return P.op.moveFloor(s, fid, dir); }); };
  ED.acts.moveTo = function (el) {
    var id = el.getAttribute('data-id'), d = P.device(ED.s, id), opts = '';
    ED.s.doc.buildings.forEach(function (b) {
      opts += '<optgroup label="' + esc(b.name) + '">' + b.floors.map(function (f) {
        var o = T[d.type].floor ? opt('f:' + f.id, f.name + ', on the floor', '') : '';
        if (T[d.type].rackable) ED.s.devices.forEach(function (r) { var p = ED.s.doc.places[r.id]; if (r.type === 'rack' && p && p.floor === f.id) o += opt('r:' + r.id, f.name + ' · ' + r.name + ' (' + P.freeU(ED.s, r.id) + ' U free)', ''); });
        return o;
      }).join('') + '</optgroup>';
    });
    if (opts.indexOf('<option') < 0) { ED.say(d.name + ' has no place to go yet. ' + (T[d.type].floor ? 'Add a floor.' : 'Put a rack on a floor first.'), 'bad'); return; }
    ED.ask({ title: 'Move ' + d.name + ' to', ok: 'Move', body: '<label>Floor or rack<select name="to">' + opts + '</select></label>', run: function (f) {
      var v = f.elements.to.value, what = v.slice(0, 1), target = v.slice(2), place, o = {};
      if (what === 'r') { var sl = P.slot(ED.s, id, target, 1, 'front'); if (!sl) return 'No room left in that rack.'; place = { rack: target, u: sl.u, side: sl.side }; }
      else { var h = P.floor(ED.s.doc, target); place = { floor: target, x: h.b.w / 2, y: h.b.d / 2 }; }
      o[id] = place; if (ED.run('Moved ' + d.name, function (s) { return P.op.place(s, o); })) { ED.jump(id); ED.say(d.name + ' moved: ' + P.where(ED.s, id).text + '.', 'good', ['undo', 'Undo']); }
    } });
  };
})();
