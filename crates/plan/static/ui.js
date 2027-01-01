'use strict';
/* words and small helpers shared by the TV and the working page */
(function () {
  var M = window.Model;
  var U = window.UI = {};
  U.esc = function (s) { return String(s).replace(/[&<>"]/g, function (c) { return { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]; }); };
  U.whole = function (s) { return U.esc(s).replace(/\b[A-Z][A-Z0-9]*(?:-[A-Z0-9]+)+\b/g, '<span class="nw">$&</span>'); };
  U.$ = function (id) { return document.getElementById(id); };
  U.device = function (a) { var v = M.vmById[a.target]; return M.byId[a.target] || (v && M.byId[v.host]) || null; };
  U.sev = function (a) { return M.acked[a.key] ? 'ack' : a.sev; };
  U.sevWord = function (a) { return M.acked[a.key] ? 'Acknowledged' : (a.sev === 'crit' ? 'Critical' : 'Warning'); };
  U.place = function (a) {
    var d = U.device(a), out; if (!d || !d.f) return 'Not on the map';
    out = M.building(d.b).short + ' · ' + M.byFloor[d.f].name + ' · ' + M.roomOf(d.b, d.f, d.room).name; if (d.rack) out += ' · ' + M.place(d).replace(', ', ' · ');
    return out;
  };
  U.where = function (a) {
    var d = U.device(a), out; if (!d || !d.f) return 'Not on the map';
    out = M.building(d.b).name + ', ' + M.byFloor[d.f].name + ', ' + M.roomOf(d.b, d.f, d.room).name; if (d.rack) out += ', ' + M.place(d);
    if (M.vmById[a.target]) out += ', on ' + d.name;
    return out;
  };
  U.ago = function (min) { return min < 1 ? 'just now' : min < 60 ? min + ' min ago' : Math.floor(min / 60) + ' h ' + (min % 60) + ' min ago'; };
  U.count = function (list) {
    var c = 0, w = 0, k = 0; list.forEach(function (a) { if (M.acked[a.key]) k++; else if (a.sev === 'crit') c++; else w++; });
    if (!c && !w) return k ? { st: 'ack', text: k + ' acknowledged' } : { st: 'ok', text: 'All systems normal' };
    var t = []; if (c) t.push(c + ' critical'); if (w) t.push(w + (w > 1 ? ' warnings' : ' warning'));
    return { st: c ? 'crit' : 'warn', text: t.join(', ') };
  };
})();
