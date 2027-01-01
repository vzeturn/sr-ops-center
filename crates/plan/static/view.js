'use strict';
/* The working page of the map: map, racks, virtual machines and devices, with what is open beside it. */
(function () {
  var M = window.Model, U = window.UI, $ = U.$, esc = U.esc, whole = U.whole, icon = window.icon, S = window.SiteMap, WORD = S.WORD, RANK = S.RANK;
  var TABS = [['map', 'Map'], ['racks', 'Racks'], ['vms', 'Virtual machines'], ['devices', 'Devices']];
  var tab = 'map', open = null, opener = null, cut = false, sortBy = { vms: ['state', -1], devices: ['state', -1] }, filt = { vms: {}, devices: {} };
  $('plan').innerHTML = '<div id="bar"><div id="tabs" role="tablist"></div><span id="status"></span>' + (window.BOOT.may.edit ? '<a class="btn main" href="/plan/edit">Edit the map</a>' : '') + '</div><p id="notice" role="status"></p>' +
    '<div class="view on" id="v-map"><div id="mapcol"><ol class="crumbs" id="crumbs"></ol><div id="map"></div><div id="kids"></div><div id="legend"></div></div><aside id="side" aria-label="Open alarms"></aside></div>' +
    '<div class="view" id="v-racks"></div><div class="view" id="v-vms"></div><div class="view" id="v-devices"></div>' +
    '<aside id="panel" aria-label="Details"><div class="band" id="pband"></div><div id="pbody"></div></aside>';
  var st = function (id) { var s = M.state(id); return '<span class="state">' + icon(s) + WORD[s] + '</span>'; };
  var alarms = function () { return M.active().sort(function (a, b) { return RANK[U.sev(b)] - RANK[U.sev(a)] || a.since - b.since; }); };
  var alarmOn = function (id) { return M.active().filter(function (a) { return a.target === id || a.affected.indexOf(id) >= 0; })[0]; };
  /* widths go through the script: the page allows no style in its text */
  var widths = function (el) { [].forEach.call(el.querySelectorAll('[data-w]'), function (u) { u.style.width = Math.max(0, Math.min(100, +u.getAttribute('data-w'))) + '%'; }); };

  var map = window.opsMap = new S($('map'), { minFont: 12, onNav: function (p) { place(p); var id = targetOf(p); if (id) details('dev', id); else close(true); } });
  function targetOf(p) { var last = p[p.length - 1]; return p.length > 3 && (M.byId[last] || M.vmById[last]) ? last : null; }
  function goTo(id, dur) { select('map'); var p = typeof id === 'string' ? M.path(id) : id; map.go(p, dur === undefined ? 900 : dur, true); place(p); }
  var kidList = [];
  function place(p) {
    var h = '<li><button type="button" data-n="0">' + esc(M.name0) + '</button></li>';
    p.forEach(function (_, i) { h += '<li><button type="button" data-n="' + (i + 1) + '">' + esc(M.label(p, i)) + '</button></li>'; });
    $('crumbs').innerHTML = h; kids();
  }
  function kids() {
    kidList = map.children() || [];
    $('kids').innerHTML = kidList.map(function (k, i) { return '<button type="button" class="btn" data-i="' + i + '">' + icon(k.st) + esc(k.label) + '<span class="sr"> ' + WORD[k.st] + '</span></button>'; }).join('');
    $('kids').hidden = !kidList.length;
  }
  $('crumbs').onclick = function (e) { var b = e.target.closest('button'); if (b) { map.go(map.path.slice(0, +b.getAttribute('data-n'))); close(true); } };
  $('kids').onclick = function (e) { var b = e.target.closest('button'); if (b) map.go(kidList[+b.getAttribute('data-i')].go); };

  /* ---------- what is open ---------- */
  function side() {
    var l = alarms(), s = M.summary();
    $('side').innerHTML = '<h2>Open alarms: ' + l.length + '</h2>' + (l.length ? '<ul class="inc">' + l.map(function (a) {
      var v = U.sev(a), first = a.steps.filter(function (x) { return x.state !== 'done'; })[0];
      return '<li><button type="button" data-inc="' + esc(a.key) + '"' + (open && open.id === a.key ? ' aria-current="true"' : '') + '>' + icon(v) + '<span><strong>' + whole(a.short) + '</strong><small>' + esc(U.place(a)) + '</small><small>' + WORD[v] + ' since ' + M.clock(a.since) + (M.acked[a.key] ? ' · ' + esc(M.acked[a.key]) : '') + '</small>' + (first ? '<small><b>Do now:</b> ' + whole(first.text) + '</small>' : '') + '</span></button></li>';
    }).join('') + '</ul>' : '<div class="empty"><b>' + (s.total ? 'Nothing is open' : 'No devices yet') + '</b>' + (s.total ? (s.ok === 1 ? '1 device answers' : s.ok + ' devices answer') + (s.none ? ', ' + s.none + ' are not monitored' : '') + '.' : 'Add devices, or switch on demo data, then place them on the map.') + '</div>');
  }

  /* ---------- details ---------- */
  function bars(id) {
    return M.measures(id).map(function (m) { return '<div class="bar"><span>' + esc(m[0]) + '</span><b>' + whole(m[1]) + '</b>' + (m[2] === undefined ? '' : '<i><u' + (m[2] >= 95 ? ' class="hot"' : '') + ' data-w="' + m[2] + '"></u></i>') + '</div>'; }).join('');
  }
  var idButton = function (id) { return '<button type="button" class="btn" data-dev="' + esc(id) + '">' + icon(M.state(id)) + esc(M.name(id)) + '</button>'; };
  function part(title, body) { return body ? '<h4>' + title + '</h4>' + body : ''; }
  function incident(a) {
    return '<h3>' + whole(a.what) + '</h3><p><b>' + whole(U.where(a)) + '</b></p><p>Since ' + M.clock(a.since) + ', ' + U.ago(a.since) + '.' + (a.owner ? ' Owner: ' + esc(a.owner) + '.' : '') + '</p>' +
      '<div class="acts">' + (a.incident ? '<a class="btn main" href="/incidents/case/' + a.incident + '">' + (M.acked[a.key] ? 'Open the incident' : 'Acknowledge in the incident') + '</a>' : '') + '<button type="button" class="btn" data-act="show">Show on the map</button></div>' +
      part('Do now', a.steps.length ? '<ol class="todo">' + a.steps.map(function (x, i) { return '<li class="' + esc(x.state || '') + '">' + (i + 1) + '. ' + whole(x.text) + (x.state === 'done' ? ' <b>Done</b>' : '') + '</li>'; }).join('') + '</ol>' : '') +
      part('Impact', a.impact && '<p>' + whole(a.impact) + '</p>') + part('Likely cause', a.cause && '<p>' + whole(a.cause) + '</p>') +
      part(esc(M.name(a.target)), bars(a.target)) +
      part('Cut off behind it: ' + a.affected.length, a.affected.length ? '<div class="links">' + a.affected.filter(function (i) { return M.all[i]; }).map(idButton).join('') + '</div>' : '');
  }
  function device(id) {
    var v = M.vmById[id], d = v ? null : M.byId[id], a = alarmOn(id), list = function (l) { return '<div class="links">' + l.map(function (x) { return idButton(x.id); }).join('') + '</div>'; };
    var h = '<h3>' + whole(M.name(id)) + '</h3><p>' + st(id) + '</p><p>' + esc(M.where(id)) + '</p><div class="acts">' + (a ? '<button type="button" class="btn main" data-inc="' + esc(a.key) + '">Open alarm: ' + esc(a.short) + '</button>' : '') +
      (M.path(id).length ? '<button type="button" class="btn" data-act="show">Show on the map</button>' : '') + (/^a\d+$/.test(id) ? '<a class="btn" href="/monitor/device/' + id.slice(1) + '">History</a>' : '') + '</div>' + part('Known', bars(id));
    if (v && v.host) h += part('Runs on', '<div class="links">' + idButton(v.host) + '</div>');
    if (d && d.virt) { var l = M.vms.filter(function (x) { return x.host === id; }); h += part('Virtual machines: ' + l.length, l.length ? list(l) : ''); }
    if (d) { var on = M.devices.filter(function (x) { return x.sw === id; }); if (on.length) h += part('Plugged into it: ' + on.length, list(on)); }
    return h;
  }
  function details(kind, id) {
    var p = $('panel'), a = kind === 'inc' ? M.alarms[id] : null, fresh = !open || open.kind !== kind || open.id !== id;
    if (kind === 'inc' ? !a : !M.all[id]) { close(true); return; }
    if (fresh && !p.classList.contains('on')) opener = document.activeElement;
    open = { kind: kind, id: id }; p.classList.add('on');
    $('pband').className = 'band ' + (a ? U.sev(a) : ''); $('pband').innerHTML = (a ? icon(U.sev(a)) + U.sevWord(a) : 'Device') + '<button type="button" data-act="close">Close</button>';
    var y = $('pbody').scrollTop; $('pbody').innerHTML = a ? incident(a) : device(id); widths($('pbody')); $('pbody').scrollTop = fresh ? 0 : y; side();
  }
  function close(quiet) { if (!open) return; open = null; $('panel').classList.remove('on'); side(); if (!quiet && opener && document.contains(opener)) opener.focus(); }
  $('plan').addEventListener('click', function (e) {
    var b = e.target.closest('[data-inc],[data-dev],[data-act]'); if (!b) return;
    var inc = b.getAttribute('data-inc'), dev = b.getAttribute('data-dev'), act = b.getAttribute('data-act');
    if (inc) { if (tab === 'map' && M.path(M.alarms[inc].target).length) goTo(M.alarms[inc].target); details('inc', inc); }
    else if (dev) { if (tab === 'map' && M.path(dev).length) goTo(dev); details('dev', dev); }
    else if (act === 'close') close();
    else if (act === 'show') { goTo(open.kind === 'inc' ? M.alarms[open.id].target : open.id); if (window.innerWidth <= 760) close(true); }
  });
  document.addEventListener('keydown', function (e) { if (e.key === 'Escape') { if (open) close(); else if (tab === 'map') map.up(); } });

  /* ---------- racks ---------- */
  function front(c, r) {
    var w = c.parentNode.clientWidth || 250, k = w / 640, h = (80 + r.size * 50) * k, d = window.devicePixelRatio || 1, g = c.getContext('2d');
    c.width = Math.round(w * d); c.height = Math.round(h * d); c.style.width = w + 'px'; c.style.height = h + 'px';
    g.setTransform(d * k, 0, 0, d * k, 0, 0); S.drawFront(g, r, 50 * k, M.state);
    g.setTransform(d, 0, 0, d, 0, 0); S.rackText(g, r, function (u, v) { return [u * k, v * k]; }, 50 * k, 11, M.state);
  }
  function racks() {
    $('v-racks').innerHTML = M.racks.length ? '<div class="rows">' + M.racks.map(function (r, i) {
      var l = r.units.filter(function (n) { return n.id; }), full = l.reduce(function (n, d) { return n + d.h; }, 0);
      return '<figure><figcaption>' + icon(S.worst(l.concat(r.side.filter(function (n) { return n.id; })).map(function (n) { return n.id; }))) + '<span><b>' + esc(r.name) + '</b><small>' + esc(M.spot(r)) + ' · ' + full + ' of ' + r.size + ' U used</small></span></figcaption><canvas data-r="' + i + '" role="img" aria-label="Front of ' + esc(r.name) + '"></canvas><button type="button" class="btn" data-go="' + esc(r.id) + '">Open on the map</button></figure>';
    }).join('') + '</div>' : '<div class="empty"><b>No racks on the map</b>Add a rack to the device list, then place it on a floor.</div>';
    [].forEach.call($('v-racks').querySelectorAll('canvas'), function (c) { front(c, M.racks[+c.getAttribute('data-r')]); });
  }
  $('v-racks').onclick = function (e) {
    var b = e.target.closest('[data-go]'), c = e.target.closest('canvas'), r;
    if (b) { r = M.rack(b.getAttribute('data-go')); goTo([r.b, r.f, r.room, r.id]); return; }
    if (!c) return; r = M.racks[+c.getAttribute('data-r')]; var q = c.getBoundingClientRect(), y = (e.clientY - q.top) / q.height * (80 + r.size * 50);
    var n = r.units.filter(function (d) { var t = S.unitTop(d.u, d.h, d.of); return d.id && y >= t && y <= t + d.h * 50; })[0]; if (n) details('dev', n.id);
  };

  /* ---------- lists ---------- */
  function read(id, name) { var l = (window.LIVE.read || {})[id] || [], i; for (i = 0; i < l.length; i++) if (l[i][0] === name) return l[i]; return null; }
  var COLS = {
    vms: [['state', 'State', function (v) { return RANK[M.state(v.id)]; }, function (v) { return st(v.id); }], ['name', 'Name', function (v) { return v.name; }, function (v) { return '<button type="button" class="row" data-dev="' + esc(v.id) + '">' + esc(v.name) + '</button>'; }],
      ['host', 'Runs on', function (v) { return v.host ? M.name(v.host) : ''; }], ['where', 'Place', function (v) { return M.where(v.id); }], ['address', 'Address', function (v) { return v.address; }], ['note', 'Note', function (v) { return v.note; }]],
    devices: [['state', 'State', function (d) { return RANK[M.state(d.id)]; }, function (d) { return st(d.id); }], ['name', 'Name', function (d) { return d.name; }, function (d) { return '<button type="button" class="row" data-dev="' + esc(d.id) + '">' + esc(d.name) + '</button>'; }],
      ['kind', 'Type', function (d) { return d.kind; }], ['where', 'Place', function (d) { return d.f ? M.spot(d) + ' · ' + M.place(d) : 'Not on the map'; }], ['address', 'Address', function (d) { return d.address; }],
      ['ms', 'Answers in', function (d) { var r = read(d.id, 'Answers in'); return r ? parseFloat(r[1]) : -1; }, function (d) { var r = read(d.id, 'Answers in'); return r ? esc(r[1]) : ''; }]]
  };
  function rows(t) {
    var f = filt[t], q = (f.q || '').toLowerCase(), by = sortBy[t], c = COLS[t].filter(function (x) { return x[0] === by[0]; })[0];
    return (t === 'vms' ? M.vms : M.devices).filter(function (d) { return (!f.st || M.state(d.id) === f.st) && (!q || COLS[t].some(function (x) { return x[0] !== 'state' && String(x[2](d)).toLowerCase().indexOf(q) >= 0; })); })
      .sort(function (a, b) { var x = c[2](a), y = c[2](b); return (typeof x === 'number' ? x - y : String(x).localeCompare(String(y), 'en', { numeric: true })) * by[1] || a.name.localeCompare(b.name, 'en', { numeric: true }); });
  }
  function body(t) {
    var l = rows(t), el = $('v-' + t);
    el.querySelector('.n-of').textContent = l.length + ' of ' + (t === 'vms' ? M.vms : M.devices).length;
    el.querySelector('thead').innerHTML = '<tr>' + COLS[t].map(function (c) { var on = sortBy[t][0] === c[0]; return '<th' + (on ? ' aria-sort="' + (sortBy[t][1] > 0 ? 'ascending' : 'descending') + '"' : '') + '><button type="button" data-sort="' + c[0] + '">' + c[1] + (on ? (sortBy[t][1] > 0 ? ' ▲' : ' ▼') : '') + '</button></th>'; }).join('') + '</tr>';
    el.querySelector('tbody').innerHTML = l.map(function (d) { return '<tr>' + COLS[t].map(function (c) { return '<td data-k="' + c[1] + '">' + (c[3] ? c[3](d) : esc(c[2](d) || '')) + '</td>'; }).join('') + '</tr>'; }).join('') || '<tr><td colspan="9">Nothing fits.</td></tr>';
  }
  function table(t) {
    var el = $('v-' + t);
    if (!el.firstChild) {
      el.innerHTML = '<div class="tools"><input type="search" placeholder="Name, type, place, address" aria-label="Find"><select aria-label="State"><option value="">Every state</option>' + Object.keys(RANK).reverse().map(function (s) { return '<option value="' + s + '">' + WORD[s] + '</option>'; }).join('') + '</select><span class="n-of"></span></div><div class="wide"><table><thead></thead><tbody></tbody></table></div>';
      el.querySelector('input').oninput = function () { filt[t].q = this.value.trim(); body(t); };
      el.querySelector('select').onchange = function () { filt[t].st = this.value; body(t); };
      el.querySelector('thead').onclick = function (e) { var b = e.target.closest('[data-sort]'); if (!b) return; var k = b.getAttribute('data-sort'); sortBy[t] = [k, sortBy[t][0] === k ? -sortBy[t][1] : 1]; body(t); var again = el.querySelector('[data-sort=' + k + ']'); if (again) again.focus(); };
    }
    body(t);
  }

  /* ---------- the page ---------- */
  function render() { if (tab === 'racks') racks(); else if (tab !== 'map') table(tab); }
  function select(t) {
    var was = tab; tab = t;
    $('tabs').innerHTML = TABS.map(function (x) { return '<button type="button" role="tab" aria-selected="' + (x[0] === t) + '" data-tab="' + x[0] + '">' + x[1] + '</button>'; }).join('');
    TABS.forEach(function (x) { $('v-' + x[0]).classList.toggle('on', x[0] === t); });
    render(); if (t === 'map' && was !== t) map.resize();
  }
  $('tabs').onclick = function (e) { var b = e.target.closest('button'); if (b) { close(true); select(b.getAttribute('data-tab')); $('tabs').querySelector('[aria-selected=true]').focus(); } };
  function status() {
    var c = cut ? { st: 'unk', text: 'No connection since ' + cut } : U.count(alarms());
    $('status').innerHTML = icon(c.st) + '<span>' + c.text + '</span>';
    $('notice').textContent = cut ? 'The server does not answer since ' + cut + '. What you see may be old.' : ''; $('notice').hidden = !cut;
  }
  function refresh() { status(); side(); kids(); if (open) details(open.kind, open.id); if (tab !== 'map') render(); map.dirty = true; }
  M.changed = function () { map.reload(); place(map.path); refresh(); };
  $('legend').innerHTML = ['ok', 'warn', 'crit', 'ack', 'unk', 'off', 'none'].map(function (s) { return '<span>' + icon(s) + WORD[s] + '</span>'; }).join('');
  window.addEventListener('resize', function () { if (tab === 'racks') racks(); });
  window.Live.on(function (ok) { cut = ok ? false : cut || M.clock(0); if (ok) M.take(); refresh(); });
  select('map'); map.go([], 0, true); place([]); refresh();
  window.planReady = true;
})();
