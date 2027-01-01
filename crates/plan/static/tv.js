/* The map on a TV. Calm: a slow tour through buildings, floors and racks. An alarm: the picture goes to its place and back, one after the other. */
(function () {
  var box, map, M, U, have = null, timer = 0, stop = 0, cur = null, known = '', shown = false;
  var el = function (id) { return document.getElementById(id); }, rem = function () { return parseFloat(getComputedStyle(document.documentElement).fontSize) || 10; };
  var HTML = '<div id="top"><b id="tvname"></b><div id="status" role="status"></div><ol class="crumbs" id="crumbs"></ol></div><div id="map"></div>' +
    '<div class="tvp" id="list"></div><div class="tvp" id="card" aria-live="polite"></div><div class="tvp" id="sum"></div><div id="legend"></div><div id="tvold" role="alert"></div>';
  function schedule(ms, f) { clearTimeout(timer); timer = setTimeout(function () { if (shown) f(); }, ms); }

  function seed(d) {
    var types = {}; d.types.forEach(function (t) { types[t.key] = t; });
    window.SEED = { version: d.version, types: types, plan: d.doc, devices: d.devices, makers: [] };
    window.BOOT = { version: d.version, may: {} };
  }
  function make() {
    planParts(); M = window.Model; U = window.UI;
    map = new window.SiteMap(el('map'), { minFont: rem() * 2 });
    map.c2.setAttribute('aria-label', 'Map of the site');
    window.addEventListener('resize', function () { map.min = rem() * 2; map.u = Math.max(1, map.min / 15); map.resize(); });
    M.changed = function () { tour(); map.reload(); };
    tour();
  }

  function crumbs(p) {
    var h = '<li>' + U.esc(M.name0) + '</li>', i;
    for (i = 0; i < p.length; i++) h += '<li>' + U.esc(M.label(p, i)) + '</li>';
    el('crumbs').innerHTML = h;
  }
  function panels(ids) { ['list', 'card', 'sum'].forEach(function (id) { el(id).classList.toggle('on', ids.indexOf(id) >= 0); }); }
  function go(path, ms) {
    var r = rem() * 2, w = function (id) { return el(id).classList.contains('on') ? el(id).offsetWidth + 2 * r : 0; };
    map.insets = { l: w('list') || r, r: w('card') || w('sum') || r, t: .5 * r, b: .4 * r };
    map.go(path, ms, true); crumbs(path);
  }
  function active() {
    var R = window.SiteMap.RANK;
    return M.active().sort(function (a, b) { return R[U.sev(b)] - R[U.sev(a)] || a.since - b.since; });
  }

  function head(all) {
    var c = U.count(all);
    el('status').className = c.st; el('status').innerHTML = window.icon(c.st) + '<span>' + U.esc(c.text) + '</span>';
  }
  function fig(st, n, text) { return '<div class="fig"><b>' + n + '</b><span>' + window.icon(st) + text + '</span></div>'; }
  function summary() {
    var s = M.summary(), calm = window.LIVE.calm, h = '<div class="figs">' + fig('ok', s.ok, 'OK') + fig('warn', s.warn, 'Warning') + fig('crit', s.crit, 'Critical') + fig('unk', s.unk, 'Cannot be reached') + '</div>';
    if (s.none || s.off) h += '<p class="v">' + [s.none ? s.none + ' not monitored' : '', s.off ? s.off + ' in maintenance' : ''].filter(Boolean).join(', ') + '</p>';
    if (calm) h += '<h2>Last incident</h2><p class="v">Over ' + U.esc(U.ago(Math.max(0, Math.round((window.LIVE.at - calm) / 60000)))) + '</p>';
    h += '<h2>Buildings</h2><table><tbody>';
    M.buildings.slice(0, 8).forEach(function (b) {
      var d = M.devices.filter(function (x) { return x.b === b.id; }), ok = d.filter(function (x) { return M.state(x.id) === 'ok'; }).length;
      h += '<tr><td>' + U.esc(b.name) + '</td><td class="n">' + ok + ' of ' + d.length + ' OK</td></tr>';
    });
    el('sum').innerHTML = h + '</tbody></table>';
  }
  function pair(name, html) { return html ? '<div class="pair"><div class="k">' + name + '</div><div class="v">' + html + '</div></div>' : ''; }
  function card(a, i, n) {
    var steps = a.steps.filter(function (s) { return !s.state; }).slice(0, 4), who = M.acked[a.key];
    el('card').className = 'tvp on ' + U.sev(a);
    var h = '<div class="band">' + window.icon(U.sev(a)) + '<span>' + U.sevWord(a) + '</span><small>' + (n > 1 ? 'Alarm ' + (i + 1) + ' of ' + n : '') + '</small></div><div class="body">' +
      '<div class="what">' + U.whole(a.what) + '</div>' + pair('Where', U.esc(U.where(a))) + pair('Since', U.esc(M.clock(a.since, a.began)) + ', ' + U.ago(a.since)) +
      pair('Impact', a.impact && U.whole(a.impact)) + pair('Likely cause', a.cause && U.whole(a.cause)) +
      (steps.length ? '<div class="do"><div class="k">Do now</div><ol>' + steps.map(function (s) { return '<li><span>' + U.whole(s.text) + '</span></li>'; }).join('') + '</ol></div>' : '') +
      '<div class="tvown">' + (a.owner ? '<span><span class="k">Team</span> <b>' + U.esc(a.owner) + '</b></span>' : '') + '<span>' + (who ? (who === true ? '<b>Somebody has taken it</b>' : 'Taken by <b>' + U.esc(who) + '</b>') : '<b>Nobody has taken it yet</b>') + '</span></div></div>';
    if (el('card').last === h) return;
    el('card').innerHTML = h; el('card').last = h;
    // Who has it stays in sight: the last steps give way when the screen is low.
    for (var body = el('card').querySelector('.body'), over = function (e) { return e.scrollHeight > e.clientHeight + 2; }, li; (over(body) || over(el('card'))) && (li = body.querySelectorAll('.do li')).length > 1;) li[li.length - 1].remove();
  }
  function list(all, key) {
    var at = Math.max(0, all.map(function (a) { return a.key; }).indexOf(key)), from = Math.max(0, Math.min(at - 3, all.length - 8)), h = '<h2>Open alarms: ' + all.length + '</h2><ul>';
    all.slice(from, from + 8).forEach(function (a) { h += '<li class="' + (a.key === key ? 'cur' : '') + '">' + window.icon(U.sev(a)) + '<div><b>' + U.whole(a.short) + '</b><span>' + U.esc(U.place(a)) + '</span><span>Since ' + U.esc(M.clock(a.since, a.began)) + '</span></div></li>'; });
    el('list').innerHTML = h + '</ul>' + (all.length > 8 ? '<p class="v">' + (all.length - 8) + ' more</p>' : '');
  }

  var TOUR = [[]];
  function tour() {
    TOUR = [[]];
    M.buildings.forEach(function (b) {
      if (!M.devices.some(function (d) { return d.b === b.id; })) return;
      if (M.buildings.length > 1) TOUR.push([b.id]);
      b.floors.forEach(function (f) {
        if (!M.devices.some(function (d) { return d.f === f.f; })) return;
        TOUR.push([b.id, f.f]);
        M.racks.filter(function (r) { return r.f === f.f; }).slice(0, 3).forEach(function (r) { TOUR.push([b.id, f.f, r.room, r.id]); });
      });
      TOUR.push([]);
    });
    if (TOUR.length > 1) TOUR.pop();
  }
  function calm() {
    cur = null; panels(['sum']); summary(); head([]);
    var path = TOUR[stop % TOUR.length]; go(path, 1400);
    schedule(path.length ? 8000 : 14000, function () { stop++; run(); });
  }
  function alarm(i) {
    var all = active(), n = all.length, a = all[Math.min(i, n - 1)], path = M.path(a.target) || [], steps = [[]], k, s = 0;
    i = Math.min(i, n - 1); cur = a.key;
    for (k = 1; k <= path.length; k++) if (!(k === path.length && k > 1 && !M.vmById[a.target] && path.length < 3)) steps.push(path.slice(0, k));
    panels(n > 1 ? ['list', 'card'] : ['card']); card(a, i, n); if (n > 1) list(all, a.key); head(all);
    (function next() {
      go(steps[s], 1000); s++;
      if (s < steps.length) return schedule(s === 1 ? 2000 : 1200, next);
      schedule(13000, function () {
        var now = active(), at = now.map(function (x) { return x.key; }).indexOf(a.key);
        if (!now.length) return run();
        if (at + 1 < now.length) alarm(at + 1); else { go([], 1200); schedule(5000, run); }
      });
    })();
  }
  function run() { if (active().length) alarm(0); else calm(); }

  /* New figures: a new alarm is shown at once, one that is over leaves, the rest only gets its words renewed. */
  function renew() {
    var all = active(), keys = all.map(function (a) { return a.key; }), was = known ? known.split('|') : [], fresh = keys.filter(function (k) { return was.indexOf(k) < 0; });
    known = keys.join('|'); map.dirty = true;
    if (fresh.length) return alarm(keys.indexOf(fresh[0]));
    if (cur ? keys.indexOf(cur) < 0 : all.length) return run();
    head(all);
    if (!cur) return summary();
    var at = keys.indexOf(cur); el('list').classList.toggle('on', all.length > 1); card(all[at], at, all.length); if (all.length > 1) list(all, cur);
  }

  wall.own('map', {
    open: function (place) {
      if (!box) { box = document.createElement('div'); box.id = 'plan'; box.className = 'tv'; box.innerHTML = HTML; }
      place.appendChild(box); shown = true; known = ''; cur = null;
      if (map) map.resize();
    },
    take: function (d, scene, big) {
      if (!big) return;
      var first = !map, other = have !== d.key;
      window.LIVE = d.live;
      if (other) { seed(big); have = d.key; }
      if (first) {
        make();
        el('legend').innerHTML = ['ok', 'warn', 'crit', 'unk', 'ack'].map(function (k) { return '<span class="state">' + window.icon(k) + window.SiteMap.WORD[k] + '</span>'; }).join('');
      } else if (other) window.Plan.emit();
      M.take();
      el('tvname').textContent = M.name0;
      box.classList.toggle('old', !!scene.old);
      el('tvold').textContent = scene.old ? scene.say + '. ' + scene.more.join(' ') : '';
      if (!known && !cur && !timer) { known = active().map(function (a) { return a.key; }).join('|'); run(); } else renew();
    },
    close: function () { shown = false; clearTimeout(timer); timer = 0; }
  });
})();
