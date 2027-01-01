'use strict';
/* The device list: a wide sheet over the editor, and alone as editor.html#devices. */
(function () {
  var ED = window.ED; if (!ED) return;
  var P = window.Plan, S = window.SEED, T = S.types, esc = ED.esc, $ = ED.$, field = ED.field;
  function how(t, a) { return t === 'patch' || t === 'rack' || !a ? 'none' : /^(https?|tcp):/.test(a) ? 'Web page' : 'Ping'; }
  var q = '', type = '', place = '', sort = 'name', dir = 1, ticked = [], opener = null;
  var opt = function (v, t, cur) { return '<option value="' + esc(v) + '"' + (String(v) === String(cur == null ? '' : cur) ? ' selected' : '') + '>' + esc(t) + '</option>'; };
  var COLS = [['name', 'Name'], ['type', 'Type'], ['maker', 'Maker and model'], ['address', 'Address'], ['how', 'Watched by'], ['where', 'On the map']];
  var placeable = function (d) { return d.type !== 'vm'; };

  function cell(d, k) {
    if (k === 'type') return T[d.type].name;
    if (k === 'maker') return [d.maker, d.model].join(' ').trim();
    if (k === 'how') { var w = how(d.type, d.address); return w === 'none' ? 'Not watched' : w; }
    if (k === 'where') return d.type === 'vm' ? P.where(ED.s, d.id).text : ED.s.doc.places[d.id] ? P.where(ED.s, d.id).text : 'Not on the map';
    return d[k] || '';
  }
  function rows() {
    return ED.s.devices.filter(function (d) {
      if (type && d.type !== type) return false;
      if (place === 'off' && (!placeable(d) || ED.s.doc.places[d.id])) return false;
      if (place === 'on' && !ED.s.doc.places[d.id]) return false;
      return !q || [d.name, d.address, T[d.type].name, d.maker, d.model, d.serial, d.owner].join(' ').toLowerCase().indexOf(q) >= 0;
    }).sort(function (a, b) { return dir * (String(cell(a, sort)).localeCompare(String(cell(b, sort)), undefined, { numeric: true }) || a.name.localeCompare(b.name, undefined, { numeric: true })); });
  }
  function head(list) {
    var all = list.length && list.every(function (d) { return ticked.indexOf(d.id) >= 0; });
    return '<tr><th class="tick"><label><input type="checkbox" data-chg="tickAll"' + (all ? ' checked' : '') + ' aria-label="Tick all shown"></label></th>' + COLS.map(function (c) { return '<th aria-sort="' + (sort === c[0] ? (dir > 0 ? 'ascending' : 'descending') : 'none') + '"><button type="button" data-act="sort" data-key="' + c[0] + '">' + c[1] + (sort === c[0] ? (dir > 0 ? ' &#9650;' : ' &#9660;') : '') + '</button></th>'; }).join('') + '<th><span class="vh">Actions</span></th></tr>';
  }
  function body(list) {
    if (!list.length) return '<tr><td colspan="8" class="none">' + (ED.s.devices.length ? 'No device matches. Clear the search or the filters.' : 'No devices yet. Register one, or take in a list.') + '</td></tr>';
    return list.map(function (d) {
      var on = !!ED.s.doc.places[d.id], t = ticked.indexOf(d.id) >= 0;
      return '<tr' + (t ? ' class="on"' : '') + '><td class="tick"><label><input type="checkbox" data-chg="tick" data-id="' + esc(d.id) + '"' + (t ? ' checked' : '') + ' aria-label="Tick ' + esc(d.name) + '"></label></td><td class="nm">' + ED.icon(d.type) + '<b>' + esc(d.name) + '</b></td><td>' + esc(T[d.type].name) + '</td><td>' + esc(cell(d, 'maker')) + '</td><td>' + esc(d.address || '') + '</td><td>' + esc(d.how) + '</td><td class="' + (on || d.type === 'vm' ? '' : 'off') + '">' + esc(cell(d, 'where')) + '</td><td class="act"><button type="button" data-act="editDev" data-id="' + esc(d.id) + '">Settings</button>' + (!placeable(d) ? '' : on ? '<button type="button" class="map" data-act="showDev" data-id="' + esc(d.id) + '">Show</button>' : '<button type="button" class="map" data-act="placeDev" data-id="' + esc(d.id) + '">Place on map</button>') + '</td></tr>';
    }).join('');
  }
  function bulk() {
    if (!ticked.length) return '';
    var on = ticked.filter(function (i) { return ED.s.doc.places[i]; }).length;
    return '<b>' + ticked.length + ' ticked</b><button type="button" class="map" data-act="bulkPlace"' + (ticked.length === on ? ' disabled' : '') + '>Place on map</button><button type="button" data-act="bulkOff"' + (on ? '' : ' disabled') + '>Take off the map</button><button type="button" class="danger" data-act="bulkDel">Delete</button><button type="button" data-act="untick">Clear</button>';
  }
  function fill() {
    var list = rows(), off = ED.s.devices.filter(function (d) { return placeable(d) && !ED.s.doc.places[d.id]; }).length;
    $('dvHead').innerHTML = head(list); $('dvBody').innerHTML = body(list); $('dvBulk').innerHTML = bulk();
    var n = hints().length; $('dvCables').hidden = !n; $('dvCables').textContent = 'Connect by found cables (' + n + ')';
    $('dvCount').textContent = list.length + ' of ' + ED.s.devices.length + ' · ' + off + ' not on the map';
  }
  /* what the devices told of their cables, for devices that nobody has connected yet */
  function hints() { return (window.SEED.hints || []).filter(function (h) { var d = P.device(ED.s, h.id); return d && !d.parent && P.device(ED.s, h.parent); }); }
  ED.acts.cables = function () {
    var all = hints(); if (!all.length) return;
    ED.ask({ title: 'Connect devices by the cables that were found', ok: 'Connect', wide: true, body: '<p class="sub">Switches and other devices told who is at the other end of each port. A device that is connected to a switch here counts as cut off, not as a fault of its own, when that switch fails.</p><div class="tablewrap"><table><thead><tr><th class="tick"></th><th>Device</th><th>Connected to</th><th>Port</th></tr></thead><tbody>' + all.map(function (h, i) {
      var d = P.device(ED.s, h.id); return '<tr><td class="tick"><label><input type="checkbox" name="c' + i + '" checked aria-label="Connect ' + esc(d.name) + '"></label></td><td>' + esc(d.name) + '</td><td>' + esc(P.device(ED.s, h.parent).name) + '</td><td>' + esc(h.port || '') + '</td></tr>';
    }).join('') + '</tbody></table></div>', run: function (f) {
      var on = all.filter(function (h, i) { return f.elements['c' + i].checked; }); if (!on.length) return 'Tick at least one device.';
      if (ED.run('Connected ' + ED.many(on.length, 'device'), function (s) {
        on.forEach(function (h) {
          var port = h.port && !s.devices.some(function (o) { return o.parent === h.parent && String(o.port) === h.port; }) ? +h.port : null;
          s = P.op.updateDevice(s, h.id, { parent: h.parent, port: port });
        }); return s;
      })) ED.say(ED.many(on.length, 'device') + ' connected.', 'good', ['undo', 'Undo']);
    } });
  };
  ED.sheet = function () {
    if (!ED.sheetOpen) return;
    var el = $('edSheet');
    ticked = ticked.filter(function (i) { return P.device(ED.s, i); });
    if (!$('dvBody')) {
      el.innerHTML = '<div class="sheet" role="dialog" aria-modal="true" aria-label="Device list"><header><h2>Device list</h2><span id="dvCount"></span><button type="button" class="primary" data-act="newDevice">Register a device</button><button type="button" data-act="csv">Take in a list (CSV)</button><button type="button" id="dvCables" data-act="cables" hidden></button><button type="button" data-act="closeSheet">Close</button></header><div class="tools"><input type="search" id="dvFind" placeholder="Name, address, type, maker, serial" aria-label="Search devices" value="' + esc(q) + '"><select data-chg="fType" aria-label="Type"><option value="">All types</option>' + Object.keys(T).map(function (k) { return opt(k, T[k].name, type); }).join('') + '</select><select data-chg="fPlace" aria-label="On the map">' + opt('', 'On the map or not', place) + opt('off', 'Not on the map', place) + opt('on', 'On the map', place) + '</select><span id="dvBulk"></span></div><div class="tablewrap"><table><thead id="dvHead"></thead><tbody id="dvBody"></tbody></table></div></div>';
    }
    fill();
  };
  ED.openSheet = function () { if (!ED.sheetOpen) opener = document.activeElement; ED.sheetOpen = true; $('edSheet').className = 'on'; ED.sheet(); $('dvFind').focus(); ED.mark(); };
  ED.closeSheet = function () {
    $('edMsg').classList.remove('top'); ED.sheetOpen = false; $('edSheet').className = ''; $('edSheet').innerHTML = '';
    if (location.hash === '#devices') history.replaceState(null, '', location.pathname + location.search);
    if (ED.view !== 'rack' && ED.fit) { ED.fit(); ED.draw(); }
    if (opener && document.body.contains(opener)) opener.focus(); ED.mark();
  };
  ED.acts.devices = function () { ED.openSheet(); };
  ED.acts.closeSheet = function () { ED.closeSheet(); };
  document.addEventListener('input', function (e) { if (e.target.id === 'dvFind') { q = e.target.value.trim().toLowerCase(); fill(); } });
  ED.changes.fType = function (el) { type = el.value; fill(); };
  ED.changes.fPlace = function (el) { place = el.value; fill(); };
  ED.changes.tick = function (el) { var id = el.getAttribute('data-id'), i = ticked.indexOf(id); if (el.checked && i < 0) ticked.push(id); if (!el.checked && i >= 0) ticked.splice(i, 1); fill(); var b = $('dvBody').querySelector('[data-id="' + id + '"]'); if (b) b.focus({ preventScroll: true }); };
  ED.changes.tickAll = function (el) { var ids = rows().map(function (d) { return d.id; }); ticked = ticked.filter(function (i) { return ids.indexOf(i) < 0; }).concat(el.checked ? ids : []); fill(); };
  ED.acts.sort = function (el) { var k = el.getAttribute('data-key'); if (sort === k) dir = -dir; else { sort = k; dir = 1; } fill(); var b = $('dvHead').querySelector('[data-key="' + k + '"]'); if (b) b.focus(); };
  ED.swapTicked = function (f) { ticked = ticked.map(f); };
  ED.acts.untick = function () { ticked = []; fill(); };

  function place_(ids) {
    var h = P.floor(ED.s.doc, ED.fid) || (function () { var b = ED.s.doc.buildings.filter(function (x) { return x.floors.length; })[0]; return b && { f: b.floors[0], b: b }; })();
    if (!h) { ED.say('Add a building and a floor first.', 'bad'); return; }
    ids = ids.filter(function (i) { var d = P.device(ED.s, i); return d && placeable(d) && !ED.s.doc.places[i]; });
    if (!ids.length) return;
    ED.closeSheet(); ED.go('floor', h.f.id); ED.armed = ids; ED.tab = 'devices'; ED.toolbar(); ED.draw(); ED.panel();
    ED.say('Click the floor or a rack to place ' + (ids.length === 1 ? P.device(ED.s, ids[0]).name : ids.length + ' devices') + '. Esc stops.');
  }
  ED.acts.placeDev = function (el) { place_([el.getAttribute('data-id')]); };
  ED.acts.bulkPlace = function () { place_(ticked.slice()); ticked = []; };
  ED.acts.showDev = function (el) { var id = el.getAttribute('data-id'); ED.closeSheet(); ED.jump(id); };
  ED.acts.bulkOff = function () { ED.takeOff(ticked.filter(function (i) { return ED.s.doc.places[i]; })); };
  function remove(ids) {
    var name = ids.length === 1 ? P.device(ED.s, ids[0]).name : ids.length + ' devices';
    var go = function () { ticked = ticked.filter(function (i) { return ids.indexOf(i) < 0; }); ED.sel = []; if (ED.run('Deleted ' + name, function (s) { return P.op.deleteDevices(s, ids); })) { ED.racks = ED.racks.filter(function (r) { return ED.s.doc.places[r]; }); if (ED.view === 'rack' && !ED.racks.length) ED.go('floor', ED.fid); ED.say(name + ' deleted.', 'good', ['undo', 'Undo']); } };
    var on = ids.filter(function (i) { return ED.s.doc.places[i]; });
    if (!on.length) { go(); return; }
    var inside = 0; on.forEach(function (i) { inside += P.inRack(ED.s, i).filter(function (x) { return ids.indexOf(x) < 0; }).length; });
    ED.ask({ title: 'Delete ' + name + '?', ok: 'Delete', danger: true, body: '<p>' + (ids.length === 1 ? P.where(ED.s, on[0]).text + '. It leaves the map now; the device itself goes when you publish.' : on.length + ' of them are on the map. They leave the map now; the devices themselves go when you publish.') + '</p>' + (inside ? '<p>' + inside + ' devices in the rack go to "Not on the map".</p>' : '') + '<p class="sub">Undo brings them back.</p>', run: function () { go(); } });
  }
  ED.acts.bulkDel = function () { remove(ticked.slice()); };
  ED.acts.delDev = function (el) { var id = el.getAttribute('data-id'); ED.acts.close(); remove([id]); };

  /* ---- one device: all settings, in four groups ---- */
  function fits(t) {
    return {
      height: T[t].rackable && t !== 'pdu', units: t === 'rack', virt: t === 'server' || t === 'blade', watch: t !== 'patch' && t !== 'rack', address: t !== 'patch' && t !== 'rack',
      parent: t !== 'vm' && t !== 'rack', host: t === 'vm', serial: t !== 'vm', hang: t !== 'rack'
    };
  }
  function select(label, name, opts, extra) { return '<label>' + label + '<select name="' + name + '" ' + (extra || '') + '>' + opts + '</select></label>'; }
  function show(f, t) {
    var ok = fits(t);
    Array.prototype.forEach.call(f.querySelectorAll('[data-if]'), function (el) { el.hidden = !ok[el.getAttribute('data-if')]; });
  }
  ED.changes.ftype = function (el) { var f = el.form, t = el.value; show(f, t); if (T[t].height !== undefined && f.elements.height) f.elements.height.value = T[t].height || 1; };
  ED.editDevice = function (id) {
    var d = id ? P.device(ED.s, id) : null, v = d || { type: type || 'ap', height: 1, units: 42 };
    var hosts = ED.s.devices.filter(function (x) { return x.type === 'server' || x.type === 'blade'; });
    var ups = ED.s.devices.filter(function (x) { return (x.type === 'switch' || x.type === 'router' || x.type === 'firewall') && x.id !== id; });
    var byName = function (a, b) { return a.name.localeCompare(b.name, undefined, { numeric: true }); };
    var only = function (k, html) { return '<div data-if="' + k + '">' + html + '</div>'; };
    var f = ED.ask({ title: d ? d.name : 'Register a device', ok: d ? 'Save' : 'Register', wide: true, body:
      '<fieldset><legend>What it is</legend><div class="grid2">' + field('Name', 'name', v.name || '', 'text', 'maxlength="60" required') + select('Type', 'type', Object.keys(T).map(function (k) { return opt(k, T[k].name, v.type); }).join(''), 'data-chg="ftype"') +
      select('Maker', 'maker', opt('', '—', v.maker) + S.makers.concat(v.maker && S.makers.indexOf(v.maker) < 0 ? [v.maker] : []).map(function (m) { return opt(m, m, v.maker); }).join('')) + field('Model', 'model', v.model || '', 'text', 'maxlength="60"') +
      only('serial', field('Serial number', 'serial', v.serial || '', 'text', 'maxlength="60"')) + only('height', field('Height (U)', 'height', v.height || 1, 'number', 'min="1" max="20"')) + only('units', field('Units in the rack (U)', 'units', v.units || 42, 'number', 'min="1" max="60"')) + only('virt', select('Runs virtual machines with', 'virt', ['', 'VMware', 'Hyper-V', 'Proxmox'].map(function (x) { return opt(x, x || 'Nothing', v.virt); }).join(''))) + '</div></fieldset>' +
      '<fieldset data-if="watch"><legend>How it is watched</legend><div class="grid2">' + field('Address', 'address', v.address || '', 'text', 'maxlength="120" placeholder="IP, name or https://..."') + field('Check every (seconds)', 'every', v.every || '', 'number', 'min="10" max="86400" placeholder="Usual"') + '<label class="check"><input type="checkbox" name="critical"' + (v.critical ? ' checked' : '') + '> Critical: alert at once</label></div><p class="sub">With an address the device is measured by ping, or as a web page when it starts with https://. SNMP and accounts of makers: under Connections.</p></fieldset>' +
      '<fieldset data-if="hang"><legend>Where it hangs</legend><div class="grid2">' + only('parent', select('Connected to switch or router', 'parent', opt('', 'Not set', v.parent) + ups.sort(byName).map(function (x) { return opt(x.id, x.name, v.parent); }).join(''))) + only('parent', field('Port', 'port', v.port || '', 'number', 'min="1" max="128"')) + only('host', select('Host', 'host', opt('', 'Not set', v.host) + hosts.sort(byName).map(function (x) { return opt(x.id, x.name, v.host); }).join(''))) + '</div></fieldset>' +
      '<fieldset><legend>Who looks after it</legend>' + field('Team or role', 'owner', v.owner || '', 'text', 'maxlength="60"') + '<label>Note<textarea name="note" rows="2" maxlength="400">' + esc(v.note || '') + '</textarea></label></fieldset>' +
      (d ? '<button type="button" class="danger del" data-act="delDev" data-id="' + esc(d.id) + '">Delete this device</button>' : ''),
      run: function (form) {
        var e = form.elements, t = e.type.value, ok = fits(t), val = function (k) { return String(e[k].value).trim(); };
        var p = { name: val('name'), type: t, maker: val('maker'), model: val('model'), serial: ok.serial ? val('serial') : '', height: ok.height ? +val('height') || 1 : T[t].height, units: ok.units ? +val('units') : 0, virt: ok.virt ? val('virt') : '', how: how(t, ok.address ? val('address') : ''), address: ok.address ? val('address') : '', every: ok.watch ? +val('every') || '' : '', critical: ok.watch && e.critical.checked, parent: ok.parent ? val('parent') || null : null, port: ok.parent && val('port') ? +val('port') : null, host: ok.host ? val('host') || null : null, owner: val('owner'), note: val('note') };
        var why = P.problem(ED.s, p, id || '');
        if (why) return why;
        try { if (d) P.op.updateDevice(ED.s, id, p); else P.op.addDevice(ED.s, p); } catch (err) { return err.message; }
        if (!ED.run(d ? 'Changed ' + p.name : 'Registered ' + p.name, function (s) { return d ? P.op.updateDevice(s, id, p) : P.op.addDevice(s, p); })) return false;
        ED.say(d ? p.name + ' saved.' : p.name + ' registered. It is not on the map yet.', 'good', ['undo', 'Undo']);
      } });
    show(f, v.type);
  };
  ED.acts.editDev = function (el) { ED.editDevice(el.getAttribute('data-id')); };
  ED.acts.newDevice = function () { ED.editDevice(null); };

  /* ---- take in a list: look first, then add ---- */
  var seen = null, good = [];
  ED.acts.csv = function () {
    seen = null;
    ED.ask({ title: 'Take in a list', ok: 'Look first', wide: true, body: '<p class="sub">First line: column names. "name" and "type" are needed. Also: maker, model, serial, address, how, every, height, units, port, owner, note.</p><label>Paste the list<textarea name="text" rows="7" data-chg="csvText" placeholder="name,type,maker,model,address&#10;AP-20,Wi-Fi access point,UniFi,U6,192.0.2.20"></textarea></label><label class="file">Or choose a CSV file<input type="file" accept=".csv,.txt,text/csv" data-chg="csvFile"></label><div id="csvLook" aria-live="polite"></div>', run: function (f) {
      var text = f.elements.text.value, ok = f.querySelector('[type=submit]');
      if (seen !== text) {
        var r = P.fromCSV(ED.s, text); if (r.error) return r.error;
        good = r.rows.filter(function (x) { return !x.why; }); seen = good.length ? text : null;
        f.querySelector('.err').textContent = '';
        f.querySelector('#csvLook').innerHTML = '<p><b>' + good.length + ' can be added</b>' + (r.rows.length - good.length ? ', ' + (r.rows.length - good.length) + ' cannot and are left out.' : '.') + '</p><div class="tablewrap"><table><thead><tr><th>Line</th><th>Name</th><th>Type</th><th>Address</th><th>Result</th></tr></thead><tbody>' + r.rows.map(function (x) { return '<tr><td>' + x.line + '</td><td>' + esc(x.dev.name) + '</td><td>' + esc(T[x.dev.type] ? T[x.dev.type].name : x.dev.type) + '</td><td>' + esc(x.dev.address || '') + '</td><td class="' + (x.why ? 'off' : '') + '">' + esc(x.why || 'OK') + '</td></tr>'; }).join('') + '</tbody></table></div>';
        ok.textContent = good.length ? 'Add ' + ED.many(good.length, 'device') : 'Look first';
        return false;
      }
      if (ED.run('Took in ' + ED.many(good.length, 'device'), function (s) { good.forEach(function (x) { s = P.op.addDevice(s, x.dev); }); return s; })) ED.say(ED.many(good.length, 'device') + ' added, not on the map yet.', 'good', ['undo', 'Undo']);
    } });
  };
  ED.changes.csvText = function (el) { if (seen === el.value) return; seen = null; el.form.querySelector('[type=submit]').textContent = 'Look first'; };
  ED.changes.csvFile = function (el) {
    var file = el.files && el.files[0]; if (!file) return;
    var f = el.form, rd = new FileReader();
    rd.onerror = function () { f.querySelector('.err').textContent = 'The file could not be read. Choose it again.'; };
    rd.onload = function () { f.elements.text.value = rd.result; seen = null; f.querySelector('[type=submit]').click(); };
    if (file.size > 500000) { f.querySelector('.err').textContent = 'The file is too large. At most 500 KB.'; return; }
    rd.readAsText(file);
  };
})();
