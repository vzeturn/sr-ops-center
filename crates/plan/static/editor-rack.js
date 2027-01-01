'use strict';
/* Rack view: front and rear with U numbers, power strips at the sides, several racks side by side. */
(function () {
  var ED = window.ED; if (!ED) return;
  var P = window.Plan, T = window.SEED.types, esc = ED.esc, $ = ED.$, H = 26;
  var FULL = { server: 1, storage: 1, blade: 1, ups: 1, nvr: 1 };

  function block(id, q, ghostSide) {
    var d = P.device(ED.s, id), h = P.height(d), style = 'bottom:' + ((q.u - 1) * H) + 'px;height:' + (h * H - 2) + 'px';
    if (ghostSide) return '<div class="blk back" data-style="' + style + '" aria-hidden="true">back of ' + esc(d.name) + '</div>';
    var vms = ED.s.devices.filter(function (v) { return v.type === 'vm' && v.host === id; });
    return '<button type="button" class="blk ' + d.type + '" data-style="' + style + '" data-act="rsel" data-id="' + esc(id) + '" data-block="' + esc(id) + '" aria-pressed="' + (ED.sel.indexOf(id) >= 0) + '" title="' + esc(d.name + ' · ' + T[d.type].name + ' · U' + q.u + (h > 1 ? '–' + (q.u + h - 1) : '')) + '">' + ED.icon(d.type) + '<b>' + esc(d.name) + '</b>' + (h > 1 ? '<small>' + esc([d.maker, d.model].join(' ').trim() || T[d.type].name) + ' · ' + h + ' U' + '</small>' : '') + (h > 1 && vms.length ? '<em>' + vms.slice(0, 6).map(function (v) { return '<i>' + esc(v.name) + '</i>'; }).join('') + (vms.length > 6 ? '<i>+' + (vms.length - 6) + '</i>' : '') + '</em>' : vms.length ? '<small>' + vms.length + ' VMs</small>' : '') + '</button>';
  }
  function face(rid, side, units) {
    var h = '<div class="face"><h4>' + (side === 'front' ? 'Front' : 'Rear') + '</h4><div class="units" data-rack="' + esc(rid) + '" data-side="' + side + '" data-style="height:' + (units * H) + 'px">', u;
    for (u = units; u >= 1; u--) h += '<div class="u' + (u % 5 ? '' : ' five') + '" data-u="' + u + '"><span>' + u + '</span></div>';
    P.inRack(ED.s, rid).forEach(function (id) {
      var q = ED.s.doc.places[id], d = P.device(ED.s, id); if (!d || q.side === 'left' || q.side === 'right') return;
      if (q.side === side) h += block(id, q); else if (FULL[d.type]) h += block(id, q, true);
    });
    return h + '<div class="fit"></div></div></div>';
  }
  function strip(rid, side, units) {
    var ids = P.inRack(ED.s, rid).filter(function (i) { return ED.s.doc.places[i].side === side; });
    return '<div class="zero" data-rack="' + esc(rid) + '" data-side="' + side + '" data-style="height:' + (units * H) + 'px" title="0 U place for a power strip, ' + side + '">' + (ids.length ? ids.map(function (id) { var d = P.device(ED.s, id); return '<button type="button" class="blk pdu" data-act="rsel" data-id="' + esc(id) + '" data-block="' + esc(id) + '" aria-pressed="' + (ED.sel.indexOf(id) >= 0) + '">' + ED.icon('pdu') + '<b>' + esc(d.name) + '</b></button>'; }).join('') : '<span>0 U · ' + side + '</span>') + '</div>';
  }
  ED.rack = function () {
    var el = $('edRack');
    if (ED.view !== 'rack') { el.className = ''; el.innerHTML = ''; return; }
    var keepTop = el.scrollTop, keepLeft = el.scrollLeft, fresh = !el.className, was = document.activeElement, wasId = was && el.contains(was) && was.getAttribute('data-block');
    var others = Object.keys(ED.s.doc.places).filter(function (id) { var d = P.device(ED.s, id); return d && d.type === 'rack' && ED.racks.indexOf(id) < 0; });
    var h = '<div class="rbar"><button type="button" data-act="floor" data-id="' + ED.fid + '">&larr; Back to the floor</button>' + (others.length ? '<label>Show beside it<select data-chg="beside"><option value="">Choose a rack…</option>' + others.map(function (id) { return '<option value="' + esc(id) + '">' + esc(P.device(ED.s, id).name + ' · ' + P.where(ED.s, id).text) + '</option>'; }).join('') + '</select></label>' : '') + '</div><div class="racks">';
    ED.racks.forEach(function (rid) {
      var r = P.device(ED.s, rid), units = r.units || 42, free = P.freeU(ED.s, rid);
      h += '<section class="rk" aria-label="' + esc(r.name) + '"><header><button type="button" class="rname" data-act="rsel" data-id="' + esc(rid) + '">' + esc(r.name) + '</button><span>' + units + ' U · <b>' + free + ' U free</b></span>' + (ED.racks.length > 1 ? '<button type="button" data-act="rclose" data-id="' + esc(rid) + '" aria-label="Close ' + esc(r.name) + '">&times;</button>' : '') + '</header><div class="cab">' + strip(rid, 'left', units) + face(rid, 'front', units) + face(rid, 'rear', units) + strip(rid, 'right', units) + '</div></section>';
    });
    el.innerHTML = h + '</div>'; ED.styled(el); el.className = 'on';
    el.scrollTop = fresh ? el.scrollHeight : keepTop; el.scrollLeft = keepLeft;
    if (wasId) { var b = el.querySelector('[data-block="' + wasId + '"]'); if (b) b.focus({ preventScroll: true }); }
  };
  ED.acts.rsel = function (el) { var id = el.getAttribute('data-id'); if (ED.armed.length) return; ED.sel = [id]; ED.tab = 'props'; ED.panel(); ED.rack(); };
  ED.acts.rclose = function (el) { ED.racks = ED.racks.filter(function (r) { return r !== el.getAttribute('data-id'); }); ED.sel = []; ED.render(); };
  ED.changes.beside = function (el) { if (el.value) ED.openRack(el.value, ED.s.doc.places[el.value].floor === ED.fid); };

  /* the unit under the pointer, as the lowest unit of the device being put there */
  function target(id, under, grab) {
    var box = under && under.closest('[data-side]'); if (!box) return null;
    var rid = box.getAttribute('data-rack'), side = box.getAttribute('data-side');
    if (side === 'left' || side === 'right') return { rack: rid, side: side, u: 1, box: box };
    var cell = under.closest('[data-u]'), u;
    if (cell) u = +cell.getAttribute('data-u'); else { var bl = under.closest('[data-block]') || under.closest('.blk'); if (!bl) return null; u = Math.round(parseFloat(bl.style.bottom) / H) + 1; }
    var units = P.device(ED.s, rid).units || 42, hgt = P.height(P.device(ED.s, id)) || 1;
    return { rack: rid, side: side, u: Math.max(1, Math.min(units - hgt + 1, u - grab)), box: box };
  }
  ED.rackHover = function (ids, under, grab) {
    Array.prototype.forEach.call(document.querySelectorAll('.fit'), function (f) { f.className = 'fit'; f.textContent = ''; });
    Array.prototype.forEach.call(document.querySelectorAll('.zero'), function (f) { f.classList.remove('ok', 'bad'); });
    var t = target(ids[0], under, grab); if (!t) return '';
    var why = P.fit(ED.s, ids[0], t.rack, t.u, t.side), hgt = P.height(P.device(ED.s, ids[0])) || 1;
    if (t.side === 'left' || t.side === 'right') t.box.classList.add(why ? 'bad' : 'ok');
    else { var f = t.box.querySelector('.fit'); f.className = 'fit ' + (why ? 'bad' : 'ok'); f.style.bottom = ((t.u - 1) * H) + 'px'; f.style.height = (hgt * H - 2) + 'px'; f.textContent = why ? why : 'U' + t.u + (hgt > 1 ? '–' + (t.u + hgt - 1) : ''); }
    return why || 'Fits at ' + (t.side === 'left' || t.side === 'right' ? 'the ' + t.side + ' side' : 'U' + t.u);
  };
  ED.rackDrop = function (ids, under, grab) {
    var t = target(ids[0], under, grab); if (!t) return;
    var s = ED.s, u = t.u, done = [], fail = null;
    ids.forEach(function (id) {
      var p = { rack: t.rack, u: u, side: t.side }, o = {};
      if (ids.length > 1) { var sl = P.slot(s, id, t.rack, u, t.side); if (sl) p = { rack: t.rack, u: sl.u, side: sl.side }; }
      o[id] = p; try { s = P.op.place(s, o); done.push(id); u = p.u + P.height(P.device(s, id)); } catch (e) { fail = e.message; }
    });
    if (!done.length) { ED.say(fail, 'bad'); return; }
    var q = s.doc.places[done[0]], r = P.device(s, t.rack).name, name = done.length === 1 ? P.device(s, done[0]).name : done.length + ' devices';
    var label = (ED.s.doc.places[done[0]] ? 'Moved ' : 'Placed ') + name + ' in ' + r;
    if (ED.run(label, function () { return s; })) { ED.sel = done.length === 1 ? done : []; ED.armed = []; ED.render(); ED.say(label + (done.length === 1 ? (q.side === 'left' || q.side === 'right' ? ', ' + q.side + ' side' : ' at U' + q.u) : '') + '.' + (fail ? ' ' + fail : ''), fail ? 'bad' : 'good', ['undo', 'Undo']); }
  };
  ED.intoRack = function (ids, rid) {
    var s = ED.s, done = 0, fail = null;
    ids.forEach(function (id) { var sl = P.slot(s, id, rid, 1, 'front'), o = {}; if (!sl) { fail = P.fit(s, id, rid, 1, 'front'); return; } o[id] = { rack: rid, u: sl.u, side: sl.side }; s = P.op.place(s, o); done++; });
    ED.armed = [];
    if (!done) { ED.say(fail || 'No room left.', 'bad'); ED.render(); return; }
    ED.run('Placed ' + (done === 1 ? P.device(s, ids[0]).name : done + ' devices') + ' in ' + P.device(s, rid).name, function () { return s; }) && ED.say('Placed in ' + P.device(s, rid).name + ': ' + P.where(s, ids[0]).text + '.', 'good', ['undo', 'Undo']);
  };
  var el = $('edRack');
  el.addEventListener('pointerdown', function (e) {
    if (e.button) return;
    if (ED.armed.length) { e.preventDefault(); ED.rackDrop(ED.armed.slice(), e.target, 0); return; }
    var b = e.target.closest('[data-block]'); if (!b) return;
    var grab = b.style.bottom ? Math.floor((b.getBoundingClientRect().bottom - e.clientY) / H) : 0;
    e.preventDefault(); b.focus({ preventScroll: true }); ED.dragDevices([b.getAttribute('data-block')], e, Math.max(0, grab));
  });
  /* arrows move by one unit, jumping over what is in the way */
  el.addEventListener('keydown', function (e) {
    var b = e.target.closest('[data-block]'); if (!b || (e.key !== 'ArrowUp' && e.key !== 'ArrowDown')) return;
    e.preventDefault(); e.stopPropagation();
    var id = b.getAttribute('data-block'), q = ED.s.doc.places[id]; if (q.side === 'left' || q.side === 'right') return;
    var dir = e.key === 'ArrowUp' ? 1 : -1, units = P.device(ED.s, q.rack).units || 42, u = q.u + dir;
    while (u >= 1 && u <= units && P.fit(ED.s, id, q.rack, u, q.side)) u += dir;
    if (u < 1 || u > units) { ED.say('No free place ' + (dir > 0 ? 'above' : 'below') + '.', 'bad'); return; }
    var o = {}; o[id] = { rack: q.rack, u: u, side: q.side }; ED.sel = [id];
    ED.run('Moved ' + P.device(ED.s, id).name + ' to U' + u, function (s) { return P.op.place(s, o); });
  });
})();
