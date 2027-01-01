'use strict';
window.EDIT_HTML = `<div id="edRoot">
  <header id="edTop">
    <a class="btn" href="/plan" title="Back to the map">Map</a>
    <h1>Edit the map</h1><span id="edDemo"></span>
    <nav id="edCrumbs" aria-label="Where you are"></nav>
    <span id="edDraft" role="status"></span><span id="edSaved" role="status"></span>
    <button type="button" data-act="undo" id="bUndo" title="Undo (Ctrl/Cmd Z)">Undo</button>
    <button type="button" data-act="redo" id="bRedo" title="Redo (Ctrl/Cmd Shift Z)">Redo</button>
    <button type="button" data-act="devices">Device list</button>
    <button type="button" data-act="versions">Versions</button>
    <button type="button" data-act="preview">Preview</button>
    <button type="button" data-act="drop" id="bDrop">Throw draft away</button>
    <button type="button" data-act="publish" id="bPublish" class="btn primary">Publish</button>
  </header>
  <div id="edBody">
    <aside id="edTree" aria-label="Buildings, floors, racks"></aside>
    <div id="edTools" role="toolbar" aria-label="Drawing tools" aria-orientation="vertical"></div>
    <main id="edMain">
      <svg id="edSvg" tabindex="0" role="application" aria-label="Drawing. Tab goes through what is on it, arrows move the selection, Enter opens it."></svg>
      <div id="edRack"></div>
      <div id="edStart"></div>
      <div id="edTip"></div>
      <div id="edFoot"><span id="edHint"></span><span id="edPos"></span><span id="edZoom"></span></div>
    </main>
    <aside id="edSide">
      <div id="edTabs" role="tablist"></div>
      <div id="edPanel"></div>
    </aside>
  </div>
  <div id="edSmall"><b>Drawing needs a larger screen.</b><span>Use a computer at least 1000 px wide. The device list works here.</span><button type="button" data-act="devices" class="btn primary">Device list</button><a class="btn" href="/plan">Back to the map</a></div>
</div>
<div id="edMsg" role="status" aria-live="polite"></div>
<div id="edSheet"></div>
<div id="edDialog"></div>
<div id="edGhost" aria-hidden="true"></div>`;
