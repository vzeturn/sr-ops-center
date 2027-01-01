'use strict';
/* Fetches the plan and the live state, then loads the script of this page. Nothing is made up here. */
(function () {
  var root = document.getElementById('plan'), mode = root.getAttribute('data-mode'), subs = [], turns = 0, text = '';
  var MAKERS = ['APC', 'Aruba', 'Brother', 'Canon', 'Cisco', 'Dell', 'Epson', 'Fortinet', 'HP', 'HPE', 'Lenovo', 'MikroTik', 'Omada', 'QNAP', 'Synology', 'UniFi', 'Zebra'];
  document.body.classList.add('full');
  function get(path) {
    return fetch(path, { cache: 'no-store', credentials: 'same-origin' }).then(function (r) {
      if (!r.ok || !/json/.test(r.headers.get('content-type') || '')) throw new Error('The server answered ' + r.status + '.');
      return r.json();
    });
  }
  function take(d) {
    var types = {}, makers = MAKERS.slice();
    d.types.forEach(function (t) { types[t.key] = t; });
    d.devices.forEach(function (x) {
      if (x.port && !isNaN(x.port)) x.port = +x.port;
      if (x.maker && makers.indexOf(x.maker) < 0) makers.push(x.maker);
    });
    window.SEED = { version: d.version, types: types, plan: d.doc, devices: d.devices, cables: d.cables || [], hints: d.hints || [], makers: makers.sort() };
    window.BOOT = { version: d.version, may: d.may, demo: d.demo };
    text = JSON.stringify([d.version, d.doc, d.devices, d.cables]);
  }
  function load(src) {
    return new Promise(function (ok, no) { var s = document.createElement('script'); s.src = src; s.onload = ok; s.onerror = function () { no(new Error('A part of this page did not load.')); }; document.head.appendChild(s); });
  }
  function fresh() {
    return get('/plan/data').then(function (d) {
      var was = text; take(d);
      if (was !== text && window.Plan) window.Plan.emit();
    });
  }
  function say(ok) { subs.forEach(function (f) { f(ok); }); }
  function poll() {
    get('/plan/live').then(function (l) {
      var other = l.version !== window.SEED.version || l.count !== window.SEED.devices.length || ++turns % 12 === 0;
      window.LIVE = l;
      return other && !window.BOOT.draft ? fresh() : null;
    }).then(function () { say(true); }, function () { say(false); }).then(function () { setTimeout(poll, document.hidden ? 20000 : 5000); });
  }
  window.Live = { on: function (f) { subs.push(f); }, get: get };
  var draft = mode === 'edit' || /[?&]draft=1/.test(location.search);
  Promise.all([get('/plan/data'), get('/plan/live'), draft ? get('/plan/draft') : null]).then(function (a) {
    take(a[0]); window.LIVE = a[1]; window.BOOT.draft = a[2] && a[2].draft;
    if (mode !== 'edit' && window.BOOT.draft) window.SEED.plan = window.BOOT.draft.doc;
    return load('/plan/' + mode + '.js');
  }).then(function () { if (mode !== 'edit') setTimeout(poll, 5000); }).catch(function (e) {
    root.innerHTML = '<div class="empty"><b>The map could not be loaded</b><span></span><button type="button" class="btn">Try again</button></div>';
    root.querySelector('span').textContent = e.message + ' ';
    root.querySelector('button').onclick = function () { location.reload(); };
  });
})();
