'use strict';
/* Plan editor, core: state, undo, draft, tree, top bar, dialogs, publish. */
(function () {
  document.getElementById('plan').innerHTML = window.EDIT_HTML;
  var root = document.getElementById('edRoot');
  var P = window.Plan, T = window.SEED.types;
  var ED = window.ED = { s: null, log: [], undo: [], redo: [], view: 'site', bid: null, fid: null, racks: [], sel: [], tool: 'select', armed: [], tab: 'devices', acts: {}, changes: {}, shut: {} };
  var $ = ED.$ = function (id) { return document.getElementById(id); };
  var esc = ED.esc = function (s) { return String(s === null || s === undefined ? '' : s).replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); };
  ED.num = function (v) { return String(Math.round(v * 10) / 10); };

  /* line icons on a 20x20 grid */
  var I = {
    rack: 'M4 2h12v16H4zM4 6h12M4 10h12M4 14h12', ups: 'M3 4h14v12H3zM11 6l-4 5h3l-1 3 4-5h-3z', pdu: 'M7 2h6v16H7zM10 5v2M10 9v2M10 13v2',
    server: 'M3 3h14v6H3zM3 11h14v6H3zM6 6h1M6 14h1', blade: 'M2 4h16v12H2zM6 4v12M10 4v12M14 4v12', storage: 'M3 5c0-4 14-4 14 0s-14 4-14 0v10c0 4 14 4 14 0V5M3 10c0 4 14 4 14 0',
    vm: 'M3 3h10v10H3zM7 13v4h10V7h-4', switch: 'M2 6h16v8H2zM5 10h1M8 10h1M11 10h1M14 10h1', router: 'M3 11h14v6H3zM6 14h1M10 11V7M6 5c2-3 6-3 8 0',
    firewall: 'M2 4h16v12H2zM2 8h16M2 12h16M7 4v4M13 4v4M10 8v4M7 12v4M13 12v4', patch: 'M2 6h16v8H2zM5 9v2M8 9v2M11 9v2M14 9v2', kvm: 'M3 3h14v9H3zM2 15h16v2H2z',
    ap: 'M10 13h.1M7 10c2-2 4-2 6 0M4 7c4-4 8-4 12 0', printer: 'M6 7V2h8v5M3 7h14v7H3zM6 12h8v6H6z', label: 'M2 6h11l5 4-5 4H2zM5 10h1', camera: 'M3 5h14l-2 7H5zM8 12v5h8M10 8h.1',
    nvr: 'M2 6h16v8H2zM6 10h.1M10 10h5', door: 'M5 18V2h10v16M3 18h14M12 10h.1', sensor: 'M10 3v9M10 12a3 3 0 1 0 .1 0M13 5h3M13 8h2', plc: 'M4 4h12v12H4zM7 2v2M13 2v2M7 16v2M13 16v2M7 8h6v4H7z',
    phone: 'M6 2h8v16H6zM9 15h2', pbx: 'M3 8h14v9H3zM6 12h.1M10 12h.1M14 12h.1M6 15h.1M10 15h.1M5 8c0-6 10-6 10 0', pc: 'M3 3h14v10H3zM7 17h6M10 13v4', tv: 'M2 4h16v11H2zM6 18h8', other: 'M10 2l8 8-8 8-8-8zM10 7v4M10 13v.1',
    select: 'M5 2l11 9H10l4 6-3 1-3-7-3 4z', hand: 'M6 10V5c0-2 3-2 3 0V3c0-2 3-2 3 0v2c0-2 3-2 3 0v8c0 3-2 5-5 5s-4-1-7-7c1-2 2-1 3 0', room: 'M3 4h14v12H3zM3 2v4M1 4h4M17 14v4M15 16h4',
    poly: 'M3 5l8-2 6 7-4 7-9-2zM3 5h.1M11 3h.1M17 10h.1', wall: 'M2 8h16v4H2zM7 8v4M13 8v4', doorway: 'M4 17V3M4 3c8 0 13 6 13 14H4', machine: 'M3 8h14v9H3zM6 8V4h5v4M6 12h.1M10 12h4', line: 'M2 9h16v4H2zM4 13v4M16 13v4M5 9V6h3v3',
    shelf: 'M3 2v16M17 2v16M3 6h14M3 11h14M3 16h14', desk: 'M2 7h16v3H2zM4 10v7M16 10v7M11 10v4h5', stairs: 'M2 17h4v-4h4V9h4V5h4', lift: 'M4 2h12v16H4zM7 8l3-3 3 3M7 12l3 3 3-3', text: 'M4 4h12M10 4v13M7 17h6', building: 'M4 18V3h12v15M2 18h16M7 6h2M11 6h2M7 10h2M11 10h2M9 18v-4h2v4'
  };
  ED.icon = function (n) { return '<svg class="i" viewBox="0 0 20 20" aria-hidden="true"><path d="' + (I[n] || I.other) + '"/></svg>'; };
  ED.iconPath = function (n) { return I[n] || I.other; };

  ED.say = function (text, kind, act) {
    var m = $('edMsg'), dlg = $('edDialog'); m.className = 'on ' + (kind || '') + (dlg && dlg.className === 'on' ? ' top' : ''); m.innerHTML = '<span>' + esc(text) + '</span>' + (act ? '<button type="button" data-act="' + act[0] + '">' + esc(act[1]) + '</button>' : '') + '<button type="button" data-act="hush" aria-label="Close message">&times;</button>';
    clearTimeout(ED.msgT); ED.msgT = setTimeout(function () { m.className = ''; }, kind === 'bad' ? 9000 : 6000);
  };
  ED.many = function (n, word) { return n + ' ' + word + (n === 1 ? '' : 's'); };
  ED.acts.hush = function () { $('edMsg').className = ''; };

  function clean() {
    if (ED.view !== 'site') {
      if (ED.view === 'floor' && !P.floor(ED.s.doc, ED.fid)) { ED.view = 'site'; }
      ED.racks = ED.racks.filter(function (r) { return ED.s.doc.places[r] && P.device(ED.s, r); });
      if (ED.view === 'rack' && !ED.racks.length) ED.view = P.floor(ED.s.doc, ED.fid) ? 'floor' : 'site';
    }
    ED.sel = ED.sel.filter(function (id) { return ED.kindOf(id); });
    ED.armed = ED.armed.filter(function (id) { return P.device(ED.s, id) && !P.where(ED.s, id).on; });
  }
  ED.kindOf = function (id) {
    if (P.device(ED.s, id)) return 'device';
    if (P.building(ED.s.doc, id)) return 'building';
    var h = ED.fid && P.floor(ED.s.doc, ED.fid); if (!h) return null;
    if (h.f.rooms.some(function (r) { return r.id === id; })) return 'room';
    return h.f.things.some(function (t) { return t.id === id; }) ? 'thing' : null;
  };
  function keepDraft() { if (ED.log.length) P.saveDraft(); else P.dropDraft(); }
  /* the page allows no style in its text: it is set from here */
  ED.styled = function (el) { [].forEach.call(el.querySelectorAll('[data-style]'), function (x) { x.style.cssText = x.getAttribute('data-style'); }); };
  /* every change goes through here: fn(state) returns the new state */
  ED.run = function (label, fn) {
    var n; try { n = fn(ED.s); } catch (e) { ED.say(e.message, 'bad'); return false; }
    ED.undo.push({ s: ED.s, n: ED.log.length, log: ED.log.slice() }); if (ED.undo.length > 100) ED.undo.shift();
    ED.redo = []; ED.added = n.added; delete n.added;
    ED.s = n; ED.log.push(label); keepDraft(); clean(); ED.render(); return true;
  };
  function step(from, to, word) {
    var u = from.pop(); if (!u) return;
    to.push({ s: ED.s, log: ED.log.slice() }); ED.s = u.s; ED.log = u.log; keepDraft(); clean(); ED.render();
    ED.say(word + ': ' + (word === 'Undone' ? to[to.length - 1].log.slice(-1)[0] : ED.log.slice(-1)[0]));
  }
  ED.acts.undo = function () { step(ED.undo, ED.redo, 'Undone'); };
  ED.acts.redo = function () { step(ED.redo, ED.undo, 'Redone'); };

  /* ---- dialogs ---- */
  var after = null;
  /* Tab stays inside what lies on top */
  document.addEventListener('keydown', function (e) {
    var box = $('edDialog').className ? $('edDialog') : ED.sheetOpen ? $('edSheet') : null; if (e.key !== 'Tab' || !box) return;
    var all = [].filter.call(box.querySelectorAll('a[href],button,input,select,textarea'), function (x) { return !x.disabled && x.getClientRects().length; }); if (!all.length) return;
    var i = all.indexOf(document.activeElement); if (i > 0 && i < all.length - 1) return;
    if (i < 0 || (e.shiftKey ? i === 0 : i === all.length - 1)) { e.preventDefault(); all[e.shiftKey ? all.length - 1 : 0].focus(); }
  });
  /* the browser's Back goes where you were in the editor; the draft does not change */
  function spot() { return { ed: 1, view: ED.view, fid: ED.fid, bid: ED.bid, racks: ED.racks.slice(), sheet: !!ED.sheetOpen }; }
  var moving = false;
  ED.mark = function () {
    var a = spot(), b = history.state; if (moving || !b || !b.ed) return;
    if (a.view === b.view && a.sheet === b.sheet && (a.view === 'site' || a.fid === b.fid) && (a.view !== 'rack' || a.racks.join() === b.racks.join())) return;
    history.pushState(a, '', location.pathname + location.search);
  };
  window.addEventListener('popstate', function (e) {
    var a = e.state; if (!a || !a.ed) { if (location.hash === '#devices') ED.openSheet(); return; }
    moving = true;
    if ($('edDialog').className) ED.acts.close();
    if (ED.dragStop) ED.dragStop();
    ED.view = a.view; ED.fid = a.fid; ED.bid = a.bid; ED.racks = a.racks.slice(); ED.sel = []; ED.armed = []; ED.poly = ED.polyFor = ED.cal = null; ED.tool = 'select'; clean();
    if (ED.sheetOpen && !a.sheet) ED.closeSheet();
    ED.render(); if (ED.view !== 'rack') { ED.fit(); ED.draw(); }
    if (a.sheet && !ED.sheetOpen) ED.openSheet();
    moving = false;
  });
  ED.ask = function (o) {
    var d = $('edDialog'); after = document.activeElement;
    d.innerHTML = '<form role="dialog" aria-modal="true" aria-label="' + esc(o.title) + '"' + (o.wide ? ' class="wide"' : '') + '><h2>' + esc(o.title) + '</h2><div class="body">' + o.body + '</div><p class="err" role="alert"></p><div class="foot"><button type="button" data-act="close">' + (o.ok ? 'Cancel' : 'Close') + '</button>' + (o.ok ? '<button type="submit" class="' + (o.danger ? 'danger' : 'primary') + '">' + esc(o.ok) + '</button>' : '') + '</div></form>';
    d.className = 'on';
    var f = d.firstChild;
    f.onsubmit = function (e) { e.preventDefault(); var why = o.run(f); if (why) f.querySelector('.err').textContent = why; else if (why !== false) ED.acts.close(); };
    var first = f.querySelector('input,select,textarea') || f.querySelector('[type=submit]') || f.querySelector('button'); if (first) { first.focus(); if (first.select) first.select(); }
    return f;
  };
  ED.acts.close = function () { if (!ED.sheetOpen) $('edMsg').classList.remove('top'); $('edDialog').className = ''; $('edDialog').innerHTML = ''; if (after && document.body.contains(after)) after.focus(); };

  /* ---- where we are ---- */
  ED.go = function (view, id) {
    ED.view = view; ED.sel = []; ED.armed = [];
    if (view === 'floor') { var h = P.floor(ED.s.doc, id); if (!h) { ED.view = 'site'; } else { ED.fid = id; ED.bid = h.b.id; } }
    if (view === 'site' && id) { ED.bid = id; ED.sel = [id]; ED.tab = 'props'; }
    ED.tool = 'select'; ED.render(); if (window.ED.fit && ED.view !== 'rack') { ED.fit(); ED.draw(); } ED.mark();
  };
  ED.openRack = function (id, keepOthers) {
    var p = ED.s.doc.places[id]; if (!p) return;
    if (ED.fid !== p.floor) { ED.fid = p.floor; ED.bid = P.floor(ED.s.doc, p.floor).b.id; }
    if (!keepOthers) ED.racks = [id]; else if (ED.racks.indexOf(id) < 0) ED.racks.push(id);
    ED.view = 'rack'; ED.sel = []; ED.render(); ED.mark();
  };
  /* go to where a device is */
  ED.jump = function (id) {
    var w = P.where(ED.s, id);
    if (!w.on && !w.rack) { ED.say(P.device(ED.s, id).name + ': ' + w.text.toLowerCase() + '.'); return; }
    var target = w.host || id, p = ED.s.doc.places[target];
    if (p && p.rack && ED.s.doc.places[p.rack]) { ED.openRack(p.rack); ED.sel = [target]; ED.tab = 'props'; ED.render(); return; }
    ED.go('floor', w.fid); ED.sel = [target]; ED.tab = 'props'; ED.render(); if (p) ED.centre(p.x, p.y);
  };

  function tree() {
    var h = '<div class="head"><b>Buildings</b><button type="button" data-act="addB" title="Add a building">+ Building</button></div><ul role="tree">', s = ED.s;
    h += '<li><button type="button" class="node' + (ED.view === 'site' ? ' cur' : '') + '" data-act="site">' + ED.icon('building') + '<span>Site</span><em>' + s.doc.buildings.length + '</em></button></li>';
    var idx = P.index(s);
    s.doc.buildings.forEach(function (b) {
      var n = b.floors.reduce(function (a, f) { return a + P.onFloor(s, f.id).length; }, 0), open = !ED.shut[b.id];
      h += '<li class="b"><button type="button" class="tw" data-act="fold" data-id="' + b.id + '" aria-expanded="' + open + '" aria-label="' + (open ? 'Close ' : 'Open ') + esc(b.name) + '">' + (open ? '&#9662;' : '&#9656;') + '</button><button type="button" class="node' + (ED.view === 'site' && ED.sel[0] === b.id ? ' cur' : '') + '" data-act="building" data-id="' + b.id + '" title="' + esc(b.name) + '"><span>' + esc(b.name) + '</span><em title="devices">' + n + '</em></button></li>';
      if (!open) return;
      b.floors.slice().reverse().forEach(function (f) {
        h += '<li class="f"><button type="button" class="node' + (ED.view !== 'site' && ED.fid === f.id ? ' cur' : '') + '" data-act="floor" data-id="' + f.id + '" title="' + esc(f.name) + '"><b>' + esc(f.short) + '</b><span>' + esc(f.name) + '</span><em>' + P.onFloor(s, f.id).length + '</em></button></li>';
        Object.keys(s.doc.places).filter(function (id) { return s.doc.places[id].floor === f.id && idx[id] && idx[id].type === 'rack'; }).forEach(function (id) {
          h += '<li class="r"><button type="button" class="node' + (ED.view === 'rack' && ED.racks.indexOf(id) >= 0 ? ' cur' : '') + '" data-act="rack" data-id="' + esc(id) + '">' + ED.icon('rack') + '<span>' + esc(idx[id].name) + '</span><em>' + P.inRack(s, id).length + '</em></button></li>';
        });
      });
      h += '<li class="f add"><button type="button" data-act="addF" data-id="' + b.id + '" data-dir="1">+ Floor above</button><button type="button" data-act="addF" data-id="' + b.id + '" data-dir="-1">+ Below</button></li>';
    });
    $('edTree').innerHTML = h + '</ul>';
  }
  function crumbs() {
    var h = '<button type="button" data-act="site">Site</button>', x = ED.view !== 'site' && P.floor(ED.s.doc, ED.fid);
    if (x) h += '<i>/</i><button type="button" data-act="building" data-id="' + x.b.id + '">' + esc(x.b.name) + '</button><i>/</i><button type="button" data-act="floor" data-id="' + x.f.id + '">' + esc(x.f.name) + '</button>';
    if (ED.view === 'rack') h += '<i>/</i><span>' + ED.racks.map(function (r) { return esc(P.device(ED.s, r).name); }).join(', ') + '</span>';
    $('edCrumbs').innerHTML = h;
  }
  function top() {
    var n = ED.log.length;
    $('edDraft').textContent = n ? 'Draft: ' + n + (n > 1 ? ' changes' : ' change') : 'All published';
    $('edDraft').className = n ? 'on' : '';
    $('bUndo').disabled = !ED.undo.length; $('bRedo').disabled = !ED.redo.length; $('bDrop').disabled = !n; $('bPublish').disabled = !n;
  }
  ED.render = function () {
    top(); crumbs(); tree(); root.setAttribute('data-view', ED.view);
    ED.draw(); ED.toolbar(); ED.panel(); ED.rack(); ED.startScreen(); ED.tip();
    if (ED.sheetOpen) ED.sheet();
  };

  ED.startScreen = function () {
    var el = $('edStart');
    if (ED.s.doc.buildings.length) { el.className = ''; el.innerHTML = ''; return; }
    el.className = 'on';
    el.innerHTML = '<h2>Add the first building</h2><p>Choose how it starts. You can change everything later.</p><div class="starts">' +
      [['both', 'Office in front, shopfloor behind', '<path d="M2 2h96v60H2z"/><path d="M2 40h96M40 40v22M70 40v22"/>'], ['office', 'Office only', '<path d="M2 2h96v60H2z"/><path d="M2 28h96M2 38h96M34 2v26M66 2v26M60 38v24"/>'], ['empty', 'Empty', '<path d="M2 2h96v60H2z"/>']].map(function (a) {
        return '<button type="button" data-act="first" data-layout="' + a[0] + '"><svg viewBox="0 0 100 64" aria-hidden="true">' + a[2] + '</svg><span>' + a[1] + '</span></button>';
      }).join('') + '</div>';
  };
  ED.acts.first = function (el) { ED.addBuilding({ name: 'Building 1', short: 'B1', w: 64, d: 32, layout: el.getAttribute('data-layout'), floors: 1 }); };
  ED.addBuilding = function (o) {
    if (ED.run('Added building ' + o.name, function (s) { return P.op.addBuilding(s, o); })) { var b = P.building(ED.s.doc, ED.added); ED.go('floor', b.floors[0].id); }
  };
  function field(label, name, value, type, extra) { return '<label>' + label + '<input name="' + name + '" type="' + (type || 'text') + '" value="' + esc(value) + '" ' + (extra || '') + '></label>'; }
  ED.field = field;
  ED.acts.addB = function () {
    var n = ED.s.doc.buildings.length + 1;
    ED.ask({ title: 'Add a building', ok: 'Add building', body: '<div class="grid2">' + field('Name', 'name', 'Building ' + n, 'text', 'maxlength="60" required') + field('Short name', 'short', 'B' + n, 'text', 'maxlength="8" required') + field('Width (m)', 'w', 64, 'number', 'min="4" max="500" step="0.5"') + field('Depth (m)', 'd', 32, 'number', 'min="4" max="500" step="0.5"') + field('Floors', 'floors', 1, 'number', 'min="1" max="20"') + '<label>Start layout<select name="layout"><option value="both">Office in front, shopfloor behind</option><option value="office">Office only</option><option value="empty">Empty</option></select></label></div>',
      run: function (f) {
        var o = { name: f.elements.name.value.trim(), short: f.elements.short.value.trim(), w: +f.elements.w.value, d: +f.elements.d.value, floors: +f.elements.floors.value, layout: f.elements.layout.value };
        if (!o.name) return 'A building needs a name.';
        if (!(o.w >= 4 && o.d >= 4)) return 'A building is at least 4 m wide and deep.';
        ED.addBuilding(o);
      } });
  };
  ED.acts.site = function () { ED.go('site'); };
  ED.acts.building = function (el) { ED.go('site', el.getAttribute('data-id')); };
  ED.acts.floor = function (el) { ED.go('floor', el.getAttribute('data-id')); };
  ED.acts.rack = function (el) { ED.openRack(el.getAttribute('data-id'), ED.view === 'rack' && ED.racks.indexOf(el.getAttribute('data-id')) < 0); };
  ED.acts.fold = function (el) { var id = el.getAttribute('data-id'); ED.shut[id] = !ED.shut[id]; tree(); };
  ED.acts.addF = function (el) {
    var bid = el.getAttribute('data-id'), dir = +el.getAttribute('data-dir'), b = P.building(ED.s.doc, bid);
    if (ED.run((dir < 0 ? 'Added basement to ' : 'Added floor to ') + b.name, function (s) { return P.op.addFloor(s, bid, dir); })) ED.go('floor', ED.added);
  };
  ED.delFloor = function (fid) {
    var h = P.floor(ED.s.doc, fid), n = P.onFloor(ED.s, fid).length;
    ED.ask({ title: 'Delete ' + h.b.name + ', ' + h.f.name + '?', ok: 'Delete floor', danger: true, body: '<p>' + h.f.rooms.length + ' rooms and ' + h.f.things.length + ' drawing items go away. <b>' + n + ' devices go back to "Not on the map"</b>; their settings stay.</p><p>You can undo this.</p>',
      run: function () { if (ED.run('Deleted floor ' + h.b.short + ' ' + h.f.name, function (s) { return P.op.deleteFloor(s, fid); })) { ED.go('site', h.b.id); ED.say('Floor deleted. ' + n + ' devices are not on the map.', '', ['undo', 'Undo']); } } });
  };
  ED.delBuilding = function (bid) {
    var b = P.building(ED.s.doc, bid), n = b.floors.reduce(function (a, f) { return a + P.onFloor(ED.s, f.id).length; }, 0);
    ED.ask({ title: 'Delete ' + b.name + '?', ok: 'Delete building', danger: true, body: '<p>' + b.floors.length + ' floors go away. <b>' + n + ' devices go back to "Not on the map"</b>; their settings stay.</p><p>You can undo this.</p>',
      run: function () { if (ED.run('Deleted building ' + b.name, function (s) { return P.op.deleteBuilding(s, bid); })) { ED.go('site'); ED.say('Building deleted. ' + n + ' devices are not on the map.', '', ['undo', 'Undo']); } } });
  };

  /* ---- publish, versions, preview ---- */
  ED.acts.publish = function () {
    var was = P.published(), checks = P.check(ED.s), diff = P.diff(was, ED.s);
    if (!diff.length) diff = ['Nothing differs from what is live.'];
    ED.ask({ title: 'Publish the plan', ok: 'Publish', wide: true,
      body: '<h3>Check first</h3><ul class="checks">' + checks.map(function (c) { return '<li class="' + (c.ok ? 'good' : 'note') + '"><b>' + (c.ok ? 'OK' : 'Look') + ':</b> <span>' + esc(c.text) + '</span></li>'; }).join('') + '</ul><h3>What changes</h3><ul class="diff">' + diff.map(function (t) { return '<li>' + esc(t) + '</li>'; }).join('') + '</ul>' + field('Note for the version list (optional)', 'what', '', 'text', 'maxlength="80"') + '<p class="sub">The map and the wall screen show the new plan at once. Earlier versions can be brought back.</p>',
      run: function (f) {
        var what = f.elements.what.value.trim() || ED.log.slice(-1)[0] + (ED.log.length > 1 ? ' and ' + (ED.log.length - 1) + ' more' : '');
        var ok = f.querySelector('[type=submit]'), err = f.querySelector('.err'); ok.disabled = true; err.textContent = '';
        P.publish(what).then(function () { ED.acts.close(); ED.log = []; ED.undo = []; ED.redo = []; ED.render(); ED.say('Published. The map now shows this plan.', 'good'); },
          function (e) { ok.disabled = false; err.textContent = e.message; });
        return false;
      } });
  };
  ED.load = function () {
    var d = P.draft(), p = P.published();
    ED.s = d ? { doc: d.doc, devices: d.devices } : { doc: p.doc, devices: p.devices }; ED.log = d ? d.log || ['Earlier changes'] : []; ED.undo = []; ED.redo = [];
    ED.s = JSON.parse(JSON.stringify(ED.s));
  };
  ED.acts.drop = function () {
    ED.ask({ title: 'Throw the draft away?', ok: 'Throw draft away', danger: true, body: '<p>' + ED.log.length + ' changes of the drawing are lost. The published plan stays as it is, and so do the settings of devices.</p><p>You can undo this while this page is open.</p>',
      run: function () { var u = { s: ED.s, log: ED.log }; ED.s = P.published(); ED.log = []; P.dropDraft(); ED.undo = [u]; clean(); ED.render(); ED.say('Draft thrown away.', '', ['undo', 'Undo']); } });
  };
  function when(at) { if (!at) return 'at the start'; var d = new Date(at), p = function (n) { return (n < 10 ? '0' : '') + n; }; return d.getFullYear() + '-' + p(d.getMonth() + 1) + '-' + p(d.getDate()) + ' ' + p(d.getHours()) + ':' + p(d.getMinutes()); }
  ED.acts.versions = function () {
    P.history().then(function (v) { ED.ask({ title: 'Versions', wide: true, body: v.length ? '<table><thead><tr><th>Time</th><th>Who</th><th>What</th><th></th></tr></thead><tbody>' + v.map(function (x, k) { return '<tr><td>' + when(x.at) + '</td><td>' + esc(x.who) + '</td><td>' + esc(x.note || 'Published') + '</td><td>' + (k ? '<button type="button" data-act="back" data-i="' + x.id + '">Bring back</button>' : '<b>Live now</b>') + '</td></tr>'; }).join('') + '</tbody></table><p class="sub">Bring back puts that version in the draft. Nothing is live until you publish. Devices that were deleted since do not come back.</p>' : '<p>Nothing was published yet.</p>' }); }, function (e) { ED.say(e.message, 'bad'); });
  };
  ED.acts.back = function (el) {
    ED.acts.close();
    P.version(+el.getAttribute('data-i')).then(function (v) {
      if (ED.run('Brought back an earlier version', function () { return v; })) { ED.go('site'); ED.say('That version is in the draft. Publish to make it live.', '', ['undo', 'Undo']); }
    }, function (e) { ED.say(e.message, 'bad'); });
  };
  ED.acts.preview = function () { window.open('/plan?draft=1', '_blank', 'noopener'); };

  document.addEventListener('click', function (e) {
    var el = e.target.closest('[data-act]'); if (!el || el.disabled) return;
    var f = ED.acts[el.getAttribute('data-act')]; if (f) { e.preventDefault(); f(el, e); }
  });
  document.addEventListener('change', function (e) { var k = e.target.getAttribute('data-chg'); if (k && ED.changes[k]) ED.changes[k](e.target, e); });

  ED.start = function () {
    ED.load();
    var first = ED.s.doc.buildings[0];
    if (first && first.floors[0]) { ED.view = 'floor'; ED.fid = first.floors[0].id; ED.bid = first.id; }
    var q = location.hash;
    if (q === '#site') ED.view = 'site';
    ED.render(); ED.fit(); ED.draw();
    history.replaceState(spot(), '', location.href);
    if (q === '#devices') ED.openSheet();
    window.addEventListener('resize', function () { ED.fit(); ED.draw(); });
    window.addEventListener('hashchange', function () { if (location.hash === '#devices') ED.openSheet(); });
  };
})();
