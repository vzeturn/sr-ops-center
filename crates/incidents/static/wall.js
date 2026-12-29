/* The page of incidents: new ones an hour, and the figures of a day. */
(() => {
  const {h, page, figs} = wall;
  page('response', d => '<h2>' + h(d.title) + '</h2><div class="hours">' + d.bars.map(b => '<i class="' + (b[0] ? '' : 'z') + '" data-css="height:' + b[1] + '%">' + (b[0] || '') + '</i>').join('') + '</div>'
    + '<div class="hx">' + d.axis.map(x => '<span>' + h(x) + '</span>').join('') + '</div>' + figs(d.figs));
})();
