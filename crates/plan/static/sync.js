'use strict';
/* Keeps the editor's work on the server: the settings of devices at once, the drawing as a draft.
   A deleted device goes when the plan is published; until then it can be undone. */
(function () {
  var P = window.Plan, BOOT = window.BOOT, base = BOOT.draft ? BOOT.draft.base : BOOT.version, kept = BOOT.draft;
  var FIELDS = ['name', 'type', 'maker', 'model', 'serial', 'height', 'units', 'virt', 'address', 'every', 'critical', 'parent', 'port', 'host', 'owner', 'note'];
  var have = {}, mine = {}, clash = null, rev = kept ? kept.rev : 0, tab = Math.random().toString(36).slice(2, 12), timer = null, running = null, again = false, down = false;
  function copy(o) { return JSON.parse(JSON.stringify(o)); }
  function word(v) { return v === null || v === undefined || v === false || v === 0 ? '' : v === true ? '1' : String(v); }
  function mirror() { have = {}; window.SEED.devices.forEach(function (d) { have[d.id] = copy(d); }); }
  function list() { return Object.keys(have).map(function (i) { return copy(have[i]); }); }
  mirror();

  function post(act, fields) {
    var b = new URLSearchParams(); Object.keys(fields).forEach(function (k) { b.append(k, fields[k]); });
    if (BOOT.demo) b.append('of-demo', '1');
    return fetch('/plan/' + act, { method: 'POST', body: b, headers: { 'x-desk': '1' }, credentials: 'same-origin' }).catch(function () {
      throw new Error('The server does not answer. Your work is on this page; it is sent again with the next change.');
    }).then(function (r) {
      return r.json().catch(function () { return {}; }).then(function (a) {
        if (r.ok && !a.refused && !a.go) return a;
        var e = new Error(a.refused || 'The server answered ' + r.status + '.'); e.status = r.status; throw e;
      });
    });
  }
  P.sendPicture = function (file) { return post('picture-add', { file: file }); };

  P.published = function () { return { doc: copy(window.SEED.plan), devices: list() }; };
  P.draft = function () { return kept ? { doc: copy(kept.doc), devices: list(), log: ['Earlier changes'] } : null; };
  P.saveDraft = function () { later(300); return true; };
  P.dropDraft = function () { later(0); };
  function later(ms) { clearTimeout(timer); timer = setTimeout(run, ms); note('Saving'); }
  function note(t) { var el = document.getElementById('edSaved'); if (el) el.textContent = t; }

  /* the id the server gave takes the place of the one made here, everywhere */
  function rename(from, to) {
    var ED = window.ED, swap = function (i) { return i === from ? to : i; };
    var fix = function (s) {
      s.devices.forEach(function (d) { if (d.id === from) d.id = to; if (d.parent === from) d.parent = to; if (d.host === from) d.host = to; });
      var p = s.doc.places; if (p[from]) { p[to] = p[from]; delete p[from]; }
      Object.keys(p).forEach(function (i) { if (p[i].rack === from) p[i].rack = to; });
    };
    var seen = []; [{ s: ED.s }].concat(ED.undo, ED.redo).forEach(function (u) { if (seen.indexOf(u.s) < 0) { seen.push(u.s); fix(u.s); } });
    ED.sel = ED.sel.map(swap); ED.racks = ED.racks.map(swap); ED.armed = ED.armed.map(swap);
  }
  function write(d, fields) {
    var was = have[d.id], gear = was && /^g/.test(d.id) && word(d.address);
    if (gear) fields = FIELDS.filter(function (k) { return word(d[k]); });
    var f = { id: was && !gear ? d.id : '' }; fields.forEach(function (k) { f[k] = word(d[k]); });
    var sent = copy(d);
    return post('device-save', f).then(function (a) {
      var id = a.id, old = d.id, now = was && !gear ? was : {};
      FIELDS.forEach(function (k) { if (fields.indexOf(k) >= 0) now[k] = sent[k]; else if (now[k] === undefined) now[k] = null; });
      now.id = id; have[id] = now; if (!was) mine[id] = 1;
      if (id !== old) { rename(old, id); window.ED.render(); }
      if (gear) { delete have[old]; return post('device-remove', { id: old }); }
    });
  }
  /* one thing that differs from the server at a time; null when nothing does */
  function next(all) {
    var s = window.ED.s, here = {}, i, d, diff, wait = [];
    s.devices.forEach(function (x) { here[x.id] = x; });
    var known = function (id) { return !id || have[id]; };
    for (i = 0; i < s.devices.length; i++) {
      d = s.devices[i]; var h = have[d.id];
      diff = FIELDS.filter(function (k) {
        if (word(d[k]) === word(h && h[k])) return false;
        if ((k === 'parent' || k === 'host') && !known(d[k])) { wait.push(d.id); return false; }
        return !(h && !d[k] && (k === 'parent' || k === 'host' || k === 'port') && h.parent && !here[h.parent] && !all);
      });
      if (!h || diff.length) return write(d, diff);
    }
    for (i in have) if (!here[i] && (all || mine[i])) return remove(i);
    return null;
  }
  function remove(id) { return post('device-remove', { id: id }).then(function () { delete have[id]; delete mine[id]; for (var k in have) { if (have[k].parent === id) have[k].parent = null; } }); }
  function devices(all) { var p = next(all); return p ? p.then(function () { return devices(all); }) : Promise.resolve(); }
  function step() {
    var ED = window.ED;
    return devices(false).then(function () {
      var gone = Object.keys(have).some(function (i) { return !P.device(ED.s, i); }), doc = JSON.stringify(ED.s.doc);
      if (!gone && doc === JSON.stringify(window.SEED.plan)) {
        if (ED.log.length) { ED.log = []; ED.render(); }
        if (!kept) return null;
        return post('draft-drop', {}).then(function () { kept = null; base = window.SEED.version; });
      }
      return post('draft-save', { base: base, doc: doc, rev: rev, tab: tab }).then(function (a) { rev = a.rev; kept = { base: base, doc: JSON.parse(doc) }; });
    });
  }
  function run() {
    clearTimeout(timer); timer = null;
    if (running) { again = true; return running; }
    if (down) { later(200); return Promise.resolve(); } /* not while something is dragged */
    running = step().then(function () { note('Saved'); }, function (e) { note('Not saved'); if (/another tab/.test(e.message)) { clash = e; window.ED.say(e.message, 'bad', ['reload', 'Load the newer one']); throw e; } window.ED.say(e.message, 'bad', window.ED.undo.length ? ['undo', 'Undo'] : undefined); throw e; })
      .finally(function () { running = null; if (again) { again = false; run().catch(function () {}); } });
    running.catch(function () {});
    return running;
  }
  document.addEventListener('pointerdown', function () { down = true; }, true);
  ['pointerup', 'pointercancel'].forEach(function (k) { document.addEventListener(k, function () { down = false; }, true); });
  window.ED.acts.reload = function () { clash = 1; location.reload(); };
  window.addEventListener('beforeunload', function (e) { if (clash) return; if (timer || running) { e.preventDefault(); e.returnValue = ''; } });

  function settled() { down = false; return (running || Promise.resolve()).catch(function () {}).then(run).then(function () { return running ? settled() : null; }); }
  P.publish = function (what) {
    var ED = window.ED;
    return settled().then(function () { if (clash) throw clash; return post('publish', { base: base, doc: JSON.stringify(ED.s.doc), note: what }); }).then(function (a) {
      window.SEED.version = BOOT.version = base = a.version; window.SEED.plan = copy(ED.s.doc); kept = null;
      return devices(true);
    }, function (e) {
      if (e.status !== 409 || e === clash) throw e;
      return window.Live.get('/plan/data').then(function (d) { if (d.version === base) throw e; base = d.version; throw new Error('Somebody else published while you were drawing. Publish again to put your plan over it; the other one stays under Versions.'); });
    });
  };
  P.history = function () { return window.Live.get('/plan/versions').then(function (a) { return a.versions; }); };
  P.version = function (id) { return window.Live.get('/plan/version/' + id).then(function (a) { return { doc: a.doc, devices: copy(window.ED.s.devices) }; }); };
})();
