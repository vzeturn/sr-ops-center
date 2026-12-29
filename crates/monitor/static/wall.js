/* Pictures of the monitoring pages: buildings, connections, stability, a large fault. */
(() => {
  const {h, hm, page, figs} = wall;
  const dots = d => d.marks.map(m => '<i class="d ' + h(m) + '"></i>').join('') + (d.rest ? '<span>+' + d.rest + '</span>' : '');

  /* The curve is 61 points on a width of 610; a minute without a value leaves a gap. */
  function curve(c) {
    const y = v => Math.max(3, 100 - v * 74 / c.mark).toFixed(1);
    let top = '', area = '', open = -1;
    c.points.concat([null]).forEach((v, i) => {
      if (v !== null) { top += (open < 0 ? 'M' : 'L') + i * 10 + ' ' + y(v); if (open < 0) { open = i; area += 'M' + i * 10 + ' 100'; } area += 'L' + i * 10 + ' ' + y(v); }
      else if (open >= 0) { area += 'L' + (i - 1) * 10 + ' 100Z'; open = -1; }
    });
    return '<div class="line" data-mark="' + h(c.text) + '"><svg viewBox="0 0 610 100" preserveAspectRatio="none" data-slide="' + c.from + '"><path class="limit" d="M0 26H620"/><path class="area" d="' + area + '"/><path class="top" d="' + top + '"/></svg></div>';
  }
  page('infra', d => '<div id="sites">' + d.sites.map(s => '<div class="site' + (s.slow ? ' slow' : '') + '"><h2><span class="name">' + h(s.name) + '</span><b>' + s.up + '<span class="soft"> / ' + s.all + '</span></b></h2>'
      + '<h2><span class="soft">' + h(s.label) + '</span><b><span data-ms>' + h(s.ms || '–') + '</span><span class="soft"> ms</span></b></h2>'
      + '<div class="dots">' + s.rows.map(r => '<span>' + h(r.name) + '</span><div>' + dots(r.dots) + '</div>').join('') + '</div>' + curve(s.curve) + '</div>').join('') + '</div>'
    + '<div class="pulse"><p>' + h(d.week.title) + '</p><div class="week">' + d.week.days.map(n => '<i class="' + (n === null ? 'q' : n ? 'n' : '') + '">' + (n === null ? '–' : n) + '</i>').join('') + '</div><p class="soft">' + h(d.week.last) + '</p></div>');

  const time = r => r.ms === null ? h(r.wait) : h(r.ms) + ' ms';
  page('areas', d => '<div class="areas">' + d.sites.map(s => '<div class="' + (s.slow ? 'slow' : '') + '"><h2>' + h(s.name) + '</h2>' + s.rows.map(r => '<div class="area"><span>' + h(r.name) + '</span><b>' + time(r) + '</b><div>' + dots(r.dots) + '</div></div>').join('') + '</div>').join('') + '</div>');

  const short = (s, n) => s.length > n ? s.slice(0, n - 1).trimEnd() + '…' : s;
  page('links', d => {
    const line = p => '<path d="' + p + '"/><path class="go" d="' + p + '"/>', where = d.sites.length > 2 ? [150, 430, 710] : d.sites.length === 2 ? [250, 610] : [430];
    const dot = (x, y, r, m) => m === 'warn' || m === 'bad' ? '<path class="mark ' + m + '" d="M' + x + ' ' + (y - r * 1.4) + 'l' + r * 1.4 + ' ' + r * 1.4 + 'l' + -r * 1.4 + ' ' + r * 1.4 + 'l' + -r * 1.4 + ' ' + -r * 1.4 + 'Z"/>'
      : '<circle class="' + h(m) + '" cx="' + x + '" cy="' + y + '" r="' + (m ? r - 2 : r) + '"/>';
    const at = d.columns.length > 1 ? [40, 190] : [190], core = 190;
    let s = '';
    if (d.columns.length > 1) s += line('M40 430H190');
    d.sites.forEach((b, i) => {
      const cy = where[i];
      if (b.tied) s += '<g class="' + (b.slow ? 'slow' : '') + '">' + line('M' + core + ' 430C300 430 300 ' + cy + ' 400 ' + cy) + '</g>';
      s += '<g class="' + (b.slow ? 'slow' : '') + '">';
      b.rows.forEach((r, k) => {
        const y = cy + (k - (b.rows.length - 1) / 2) * 88;
        if (b.known && r.known) s += line('M400 ' + cy + 'C500 ' + cy + ' 490 ' + y + ' 580 ' + y) + dot(580, y, 14, '');
        s += '<text class="s" x="628" y="' + (y - 24) + '">' + h(short(r.name, 16)) + ' <tspan>' + time(r) + '</tspan></text>';
        r.dots.marks.forEach((m, j) => { s += dot(640 + j * 34, y, 12, m); });
        if (r.dots.rest) s += '<text class="s" x="' + (636 + r.dots.marks.length * 34) + '" y="' + (y + 11) + '">+' + r.dots.rest + '</text>';
      });
      s += (b.known ? dot(400, cy, 22, b.mark) : '') + '<text x="345" y="' + (cy - 46) + '">' + h(short(b.name, 9)) + '</text></g>';
    });
    d.columns.forEach((c, i) => { s += dot(at[i], 430, 26, c.mark) + '<text class="s" x="' + (at[i] - 40) + '" y="506">' + h(c.name) + '</text>'; });
    return '<svg id="tree" viewBox="0 0 1150 860">' + s + '</svg>';
  });

  page('stable', d => '<h2>' + h(d.title) + '</h2><div class="cal"><span></span>' + d.head.map(x => '<em>' + h(x) + '</em>').join('') + '<em></em>'
    + d.rows.map(r => '<span>' + h(short(r.site, 14)) + ' <small>' + h(short(r.name, 14)) + '</small></span>' + r.days.map(n => '<i class="' + (n === null ? 'q' : n ? 'n' : '') + '">' + (n === null ? '–' : n || '') + '</i>').join('') + '<span class="up">' + h(r.share) + '</span>').join('') + '</div>' + figs(d.figs));

  const steps = list => '<div class="steps">' + list.map(s => '<div class="' + h(s.state) + '">' + h(s.text) + (s.at ? ' <b>' + h(s.at) + '</b>' : '') + '</div>').join('') + '</div>';
  const mark = '<i class="d bad"></i>';
  page('fault', d => '<div class="fault"><div class="duo"><div><h2 class="soft">' + h(d.lasted) + '</h2><div class="clock" data-from="' + d.since + '"></div></div><div class="ok"><h2 class="soft">' + h(d.still) + '</h2><div class="clock">' + d.up + '</div></div></div>'
    + '<div class="root">' + (d.shape.front ? mark + '<u></u>' : '') + '<div><div class="behind">' + mark.repeat(d.shape.behind) + (d.shape.rest ? '<b>+' + d.shape.rest + '</b>' : '') + '</div><p>' + h(d.shape.text) + '</p></div></div>'
    + '<div><h2>' + h(d.title) + '</h2><div class="hour">' + d.hour.map(x => '<i class="' + (x ? 'bad' : '') + '"></i>').join('') + '</div></div>' + steps(d.steps) + '</div>');
  page('faults', d => '<div class="fault many' + (d.list.length > 2 ? ' tight' : '') + '">' + d.list.map(f => '<div><h2>' + h(f.name) + '</h2><div class="duo"><div class="clock" data-from="' + f.since + '"></div><div><div class="num">' + f.devices + '</div><p class="soft">' + h(f.word) + '</p></div></div>'
    + (f.step ? '<p class="' + (f.step.state === 'now' ? 'open' : 'soft') + '">' + h(f.step.text) + (f.step.at ? ' ' + h(f.step.at) : '') + '</p>' : '') + '</div>').join('') + (d.rest ? '<p class="rest">' + h(d.rest) + '</p>' : '') + '</div>');
})();
