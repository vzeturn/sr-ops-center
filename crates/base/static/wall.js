/* The frame of a wall page. The server writes every sentence and figure; this file draws, turns the pages and
   notices when the data gets old. Runs for months in the browser of a TV: Chromium 85, no reload, nothing kept that grows. */
'use strict';
const wall = (() => {
  const $ = id => document.getElementById(id), body = document.body, BUILD = body.dataset.build, POLL = 3000;
  /* A kind that draws by itself and keeps its picture from one answer to the next: {open(box), take(d, scene), close()}. */
  const own = {}, big = {};
  let held = null;
  const draw = {}, words = {
    vi: {locale: 'vi-VN', fresh: 'Số liệu vừa cập nhật', ago: s => 'Số liệu ' + s + ' giây trước', old: m => 'Số liệu cũ ' + m + ' phút', odd: 'Giờ của số liệu không khớp', pause: 'Đang tạm dừng · ',
      lost: 'Mất kết nối số liệu', again: at => ['Đang tự nối lại. Hình bên là tình trạng lúc ' + at + ', chưa chắc còn đúng.'],
      wait: ['Màn hình TV', 'Đang nối với máy chủ', 'Số liệu sẽ tự hiện trên màn\u00a0hình.'],
      none: ['Màn hình TV', 'Chưa nhận được số liệu', 'Số liệu sẽ tự hiện trên màn\u00a0hình.', 'Màn hình đã nối với máy chủ. Máy chủ chưa gửi kết quả đo nào.'],
      empty: ['Màn hình TV', 'Chưa có trang nào', 'Quản trị viên chọn trang cho màn hình này ở mục Màn hình TV.'],
      closed: ['Màn hình TV', 'Màn hình đã được ngắt', 'Địa chỉ này không còn dùng được.', 'Nếu vẫn cần màn hình này, quản trị viên tạo địa chỉ mới ở mục Màn hình TV.']},
    en: {locale: 'en-GB', fresh: 'Data is up to date', ago: s => 'Data from ' + s + ' seconds ago', old: m => 'Old data, ' + m + ' minutes', odd: 'The time of the data does not fit', pause: 'Paused · ',
      lost: 'No connection to the data', again: at => ['Connecting again by itself. The picture shows ' + at + ' and may no longer be right.'],
      wait: ['TV screen', 'Connecting to the server', 'The screen starts by itself with the first data.'],
      none: ['TV screen', 'No data yet', 'The screen starts by itself with the first data.', 'The screen is connected. The server has not sent a result yet.'],
      empty: ['TV screen', 'No page chosen', 'The administrator chooses the pages of this screen under TV screens.'],
      closed: ['TV screen', 'This screen was closed', 'This address is no longer in use.', 'If the screen is still needed, the administrator makes a new address under TV screens.']}};
  let t = words.vi, data = null, got = 0, shown = '', at = 0, turned = 0, pause = false, closed = false, busy = false;

  /* Text of the data never becomes HTML. */
  const h = s => String(s).replace(/[&<>"']/g, c => '&#' + c.charCodeAt(0) + ';');
  /* A headline breaks between words; these are one word in two syllables. */
  const whole = s => s.replace(/(phản|kết|thiết|sự|tòa|khu|rủi|số|cảnh|quá|màn|máy) (hồi|nối|bị|cố|nhà|vực|ro|liệu|báo|hạn|hình|chủ)(?![a-zà-ỹ])/gi, '$1\u00a0$2');
  const two = n => String(n).padStart(2, '0');
  /* The clock of a TV may be wrong: time is the time of the server plus what has passed here since. */
  const now = () => data ? data.now + (performance.now() - got) : Date.now();
  const local = ms => new Date(ms + (data ? data.tz : -new Date().getTimezoneOffset()) * 60000);
  const hm = ms => two(local(ms).getUTCHours()) + ':' + two(local(ms).getUTCMinutes());
  const num = (n, d) => n.toLocaleString(t.locale, {minimumFractionDigits: d || 0, maximumFractionDigits: d || 0});
  const long = ms => { const s = Math.max(0, Math.floor(ms / 1000)), hours = Math.floor(s / 3600); return (hours ? hours + ':' + two(Math.floor(s / 60) % 60) : Math.floor(s / 60)) + ':' + two(s % 60); };
  const plain = (words, tone) => ({page: 'frame', kind: 'empty', where: words[0], tone: tone || 'none', say: words[1], more: [words[2]], fig: null, d: {text: words[3] || ''}});

  /* Changes only what is different, so that a moving line does not start again with every new figure. */
  function patch(have, want) {
    if (have.nodeType !== want.nodeType || have.nodeName !== want.nodeName) { have.replaceWith(want); return; }
    if (have.nodeType !== 1) { if (have.nodeValue !== want.nodeValue) have.nodeValue = want.nodeValue; return; }
    for (const a of [...have.attributes]) if (!want.hasAttribute(a.name) && a.name !== 'style') have.removeAttribute(a.name);
    for (const a of [...want.attributes]) if (have.getAttribute(a.name) !== a.value) have.setAttribute(a.name, a.value);
    children(have, want);
  }
  function children(have, want) {
    const a = [...have.childNodes], b = [...want.childNodes];
    b.forEach((n, i) => a[i] ? patch(a[i], n) : have.appendChild(n));
    a.slice(b.length).forEach(n => n.remove());
  }
  function put(el, html) {
    const next = document.createElement('div');
    next.innerHTML = html;
    children(el, next);
    /* The page allows no style in HTML; sizes that come from data are set here. */
    el.querySelectorAll('[data-css]').forEach(x => x.dataset.css.split(';').forEach(p => { const i = p.indexOf(':'); x.style.setProperty(p.slice(0, i), p.slice(i + 1)); }));
  }

  /* Data from the future was dated by another clock: nobody knows how old it is. */
  const age = () => { const ms = data && data.seen !== null ? now() - data.seen : Infinity; return ms < -10000 ? Infinity : ms; };
  function scene() {
    if (closed) return plain(t.closed);
    if (!data) return plain(t.wait);
    if (!data.scenes.length && !data.alarm) return plain(t.empty);
    const s = data.alarm || data.scenes[at % data.scenes.length];
    if (s.tone === 'none') return s;
    if (data.seen === null) return plain(t.none);
    if (age() > data.limit) return Object.assign({}, s, {tone: 'none', say: t.lost, more: t.again(hm(data.seen)), fig: null, old: true});
    return s;
  }
  function show() {
    const s = scene(), key = s.page + '/' + s.kind + '/' + (data && !data.alarm ? at : ''), text = JSON.stringify(s) + key;
    if (text === show.last) return;
    show.last = text;
    const paint = fresh => {
      if (fresh) for (const id of ['more', 'fig', 'stage']) $(id).textContent = '';
      body.dataset.tone = s.tone;
      const self = own[s.kind] || null;
      if (held && held !== self) { held.close(); $('stage').textContent = ''; }
      body.classList.toggle('whole', !!self);
      if (self && (held !== self || fresh)) { $('stage').textContent = ''; self.open($('stage')); }
      held = self;
      $('where').textContent = s.where; $('say').textContent = whole(s.say);
      put($('more'), s.more.map(h).join('<br>'));
      put($('fig'), s.fig ? '<b class="' + (s.fig.n.length > 5 ? 'wide' : '') + '">' + h(s.fig.n) + (s.fig.of ? '<small>\u00a0/\u00a0' + h(s.fig.of) + '</small>' : '') + '</b>' + s.fig.text.map(h).join('<br>') : '');
      if (self) self.take(s.d, s, big[s.d.key]); else put($('stage'), (draw[s.kind] || draw.empty)(s.d, s));
      const many = data && !closed && !data.alarm ? data.scenes : [];
      put($('pages'), many.length > 1 ? many.map((_, i) => '<i class="' + (i === at % many.length ? 'on' : '') + '"></i>').join('') : '');
      live();
    };
    if (key === shown) return paint();
    const first = !shown;
    shown = key;
    if (first) return paint(true);
    for (const id of ['stage', 'field']) $(id).classList.add('out');
    clearTimeout(show.wait);
    show.wait = setTimeout(() => { paint(true); for (const id of ['stage', 'field']) $(id).classList.remove('out'); }, 700);
  }

  function live() {
    const ms = now(), s = Math.max(0, Math.round(age() / 1000)), shows = scene(), known = data && !closed && data.seen !== null && (shows.old || shows.kind !== 'empty');
    $('demo').hidden = !(data && data.demo);
    $('time').textContent = data ? hm(ms) : '';
    const old = known && age() > data.limit;
    $('age').textContent = (pause ? t.pause : '') + (!known ? '' : old ? (s < 120 ? t.ago(s) : s < Infinity ? t.old(Math.round(s / 60)) : t.odd) : s < 2 ? t.fresh : t.ago(s));
    $('age').className = old ? 'old' : '';
    /* The picture wanders by a few pixels and is dimmed at night, so nothing burns in. */
    const m = Math.floor(ms / 60000), hour = local(ms).getUTCHours(), dim = data ? data.dim : [20, 6];
    const step = n => ((Math.abs(n % 16 - 8) - 4) * .3).toFixed(1) + 'rem';
    $('wall').style.transform = 'translate(' + step(m) + ',' + step(Math.floor(m / 16)) + ')';
    const night = dim[0] > dim[1] ? hour >= dim[0] || hour < dim[1] : hour >= dim[0] && hour < dim[1];
    body.classList.toggle('night', night && ['ok', 'none'].includes(body.dataset.tone));
    document.querySelectorAll('[data-from]').forEach(el => { el.textContent = long(ms - el.dataset.from); });
    /* A curve moves with the time, one step in the minute between two points. */
    document.querySelectorAll('[data-slide]').forEach(el => {
      const part = Math.min(1, Math.max(0, (ms + 1000 - el.dataset.slide) / 60000)), back = part < (el.part || 0);
      el.part = part;
      el.style.transition = back ? 'none' : 'transform 1s linear';
      el.style.transform = 'translateX(' + (-part * 100 / 61).toFixed(3) + '%)';
    });
  }

  const turn = n => { const many = data ? data.scenes.length : 1; at = (at + n + many) % Math.max(1, many); turned = performance.now(); show(); };
  function take(next) {
    const page = data && data.scenes.length ? data.scenes[at % data.scenes.length] : null, sames = s => page && s.page === page.page;
    const nth = page ? data.scenes.slice(0, at % data.scenes.length).filter(sames).length : 0;
    data = next; got = performance.now(); closed = false;
    /* The big parts are kept once, and only those that are still shown. */
    const keys = data.scenes.map(s => s.d && s.d.key).filter(k => k);
    for (const k of Object.keys(big)) if (!keys.includes(k)) delete big[k];
    for (const s of data.scenes) if (s.d && s.d.key) { if (s.d.big) big[s.d.key] = s.d.big; delete s.d.big; }
    if (words[data.lang] && t !== words[data.lang]) { t = words[data.lang]; document.documentElement.lang = data.lang; }
    /* Pages may come and go; the screen stays on the one it shows. */
    const same = data.scenes.map((s, i) => [s, i]).filter(x => sames(x[0]));
    at = same.length ? same[Math.min(nth, same.length - 1)][1] : 0;
    if (data.build !== BUILD) renew();
  }
  /* The product was updated: load the new page, at most once in five minutes. */
  function renew() {
    let last = 0;
    try { last = +sessionStorage.getItem('renewed') || 0; } catch (e) { return; }
    if (Math.abs(Date.now() - last) < 300000) return;
    try { sessionStorage.setItem('renewed', Date.now()); } catch (e) { return; }
    location.reload();
  }
  async function ask() {
    if (busy) return;
    busy = true;
    const stop = new AbortController(), timer = setTimeout(() => stop.abort(), 8000);
    try {
      const r = await fetch(location.pathname.replace(/\/$/, '') + '/data' + (Object.keys(big).length ? '?have=' + Object.keys(big).join(',') : ''), {cache: 'no-store', signal: stop.signal});
      const next = r.ok || r.status === 410 ? await r.json() : null;
      if (r.ok) take(next);
      else if (r.status === 410 && next.closed) { closed = true; data = null; }
    } catch (e) { /* The age of the data says it. */ }
    clearTimeout(timer);
    busy = false;
    show();
    setTimeout(ask, closed ? 60000 : POLL);
  }

  draw.empty = d => '<div class="empty">' + h(d.text || '') + '</div>';
  draw.today = d => d.bands.map(b => '<div class="band">' + (draw['band-' + b.kind] || draw.empty)(b) + '</div>').join('');
  const head = b => '<header><h2>' + h(b.title) + '</h2><span class="soft">' + h(b.note || '') + '</span>' + (b.num ? '<div class="num">' + h(b.num) + '</div>' : '') + '</header>';
  draw['band-day'] = b => head(b) + '<div class="day">' + b.marks.map(m => '<i class="' + h(m) + '"></i>').join('') + '</div><div class="hx">' + b.axis.map(x => '<span>' + h(x) + '</span>').join('') + '</div>';
  draw['band-mix'] = b => head(b) + '<div class="mix">' + b.parts.map(p => '<i class="lv-' + h(p.level) + '" data-css="--n:' + Math.max(b.least || 0, p.n) + '">' + h(p.text) + '</i>').join('') + '</div>';
  draw['band-next'] = b => head(b) + '<div class="next">' + b.items.map(x => '<div><b>' + h(x[0]) + '</b><span class="soft">' + h(x[1]) + '</span></div>').join('') + '</div>';
  const figs = list => '<div class="figs four">' + list.map(f => f.parts ? '<div class="sev">' + f.parts.map(p => '<div><div class="num">' + h(p[0]) + '</div><p>' + h(p[1]) + '</p></div>').join('') + '</div>'
    : '<div><div class="num">' + h(f.n) + (f.of ? '<span class="soft">/' + h(f.of) + '</span>' : '') + '</div><p>' + h(f.text) + '</p></div>').join('') + '</div>';

  return {
    page: (kind, f) => { draw[kind] = f; }, own: (kind, f) => { own[kind] = f; }, h, hm, num, figs,
    start() {
      addEventListener('keydown', e => { if (e.key === 'ArrowRight') turn(1); else if (e.key === 'ArrowLeft') turn(-1); else if (e.key === ' ') { pause = !pause; live(); } });
      show(); ask();
      setInterval(() => {
        live(); show();
        if (!data || data.alarm || pause) turned = performance.now();
        else if (performance.now() - turned >= data.seconds * 1000) turn(1);
      }, 1000);
      if ('serviceWorker' in navigator && isSecureContext) navigator.serviceWorker.register('/tv/sw.js').catch(() => {});
    }
  };
})();
