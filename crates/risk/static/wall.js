/* The pages of the risk register: the map of likelihood and impact, and the groups of the NIST framework. */
(() => {
  const {h, page} = wall;
  const fact = f => '<div><div class="num">' + h(f.n) + (f.of ? '<span class="soft">/' + h(f.of) + '</span>' : '') + '</div><p>' + h(f.text) + '</p>'
    + (f.bars && f.bars.length ? '<div class="bars">' + f.bars.map(n => '<i data-css="height:' + n + '%"></i>').join('') + '</div>' : '') + '</div>';
  page('risk', d => '<div id="riskgrid"><div class="up"><span>' + h(d.axes.up[0]) + '</span><span>' + h(d.axes.up[1]) + '</span></div>'
    + '<div><div class="heat">' + d.cells.map(c => '<i class="lv-' + h(c[0]) + (c[1] ? ' has' : '') + '">' + (c[1] || '') + '</i>').join('') + '</div><div class="axis"><span>' + h(d.axes.right[0]) + '</span><span>' + h(d.axes.right[1]) + '</span></div></div>'
    + '<div class="facts">' + d.facts.map(row => row.length > 1 ? '<div class="pairs">' + row.map(fact).join('') + '</div>' : fact(row[0])).join('') + '</div></div>');
  page('nist', d => '<div class="nist">' + d.rows.map(r => '<span>' + h(r[0]) + '</span><i data-css="--w:' + r[2] + '%"></i><b>' + r[1] + '</b>').join('') + '</div>');
})();
