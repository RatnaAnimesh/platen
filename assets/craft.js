// The page's side of an editor in Platen's window. See src/craft.rs and src/app/desk.rs.
(() => {
  const tell = (what, name = '', body = '') => window.ipc.postMessage(JSON.stringify({ what, name, body }));
  const base64 = blob => new Promise(done => {
    const r = new FileReader();
    r.onload = () => done(r.result.slice(r.result.indexOf(',') + 1));
    r.readAsDataURL(blob);
  });

  // Saving means a download to a page. Platen takes it instead, before any dialog.
  window.showSaveFilePicker = undefined;
  const blobs = new Map(), make = URL.createObjectURL, drop = URL.revokeObjectURL;
  URL.createObjectURL = b => { const u = make.call(URL, b); blobs.set(u, b); return u; };
  URL.revokeObjectURL = u => { blobs.delete(u); drop.call(URL, u); };
  const click = HTMLAnchorElement.prototype.click;
  HTMLAnchorElement.prototype.click = function () {
    const blob = this.download && blobs.get(this.href);
    if (!blob) return click.call(this);
    const name = this.download;
    base64(blob).then(b => tell('save', name, b));
  };

  // A web view inside another view gets no Edit menu on a Mac, so the keys for it are passed on by hand.
  if (navigator.platform.startsWith('Mac')) addEventListener('keydown', e => {
    const what = { c: 'copy', x: 'cut', v: 'paste' }[e.key.toLowerCase()];
    if (what && e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey) tell('key', what);
  }, true);

  const api = () => window.vectorcraft;
  const open = async name => {
    const bytes = await (await fetch('/art/' + encodeURIComponent(name))).arrayBuffer();
    if (api()) return api().openFile(name, new Uint8Array(bytes));
    // PhotoCraft takes what is dropped on it. 0.24.6 reads every file twice and would open it twice.
    const file = new File([bytes], name), files = new DataTransfer();
    let read = false;
    file.arrayBuffer = () => read ? Promise.reject(new Error('open already')) : (read = true, Promise.resolve(bytes));
    Object.defineProperty(files, 'files', { value: Object.assign([file], { item: i => [file][i] ?? null }) });
    const e = new DragEvent('drop', { clientX: 4, clientY: 4, cancelable: true }); // its menu bar: not on to a picture
    Object.defineProperty(e, 'dataTransfer', { value: files });
    document.querySelector('canvas').dispatchEvent(e);
  };
  window.platenOpen = name => open(name).catch(e => tell('failed', name, String(e.message ?? e)));

  // Whether closing would lose something. VectorCraft says so; PhotoCraft does when a browser asks before it leaves.
  let unsaved = false;
  const ask = async () => {
    const e = new Event('beforeunload', { cancelable: true });
    if (!api()) dispatchEvent(e);
    const docs = api() ? (await api().request('ui.inspect')).documents : [{ dirty: e.defaultPrevented }];
    const now = docs.some(d => d.dirty);
    if (now !== unsaved) tell('unsaved', '', (unsaved = now) ? 'yes' : '');
  };

  // VectorCraft can be asked for a picture of unsaved work. Wait for a pause, so as not to slow anybody down.
  let last = '', shown = '', shows = null;
  const look = async () => {
    const d = await api().request('document.inspect', { depth: 0 }).catch(() => ({}));
    const now = d.path + ' ' + d.revision;
    if (shows && (d.path !== shows || !d.dirty)) { tell('settled', shows); shown = ''; shows = null; }
    if (d.path && d.dirty && now === last && now !== shown) {
      const what = { format: 'png', background: 'transparent', width: 2400 };
      const r = await api().request('app.export', what).catch(() => null);
      if (r) { tell('draft', d.path, r.dataBase64); shows = d.path; }
      shown = now;
    }
    last = now;
  };
  (async () => {
    const nap = ms => new Promise(r => setTimeout(r, ms));
    // An editor that cannot start falls over with its sign still up, or writes on the sign. Nobody else hears of it.
    let fell = null;
    addEventListener('error', e => fell ??= e.error && String(e.error)); // a mere notice comes without an error
    for (;;) {
      const sign = document.querySelector('[id$=_loading]');
      if (!sign && document.querySelector('canvas')) break;
      if (sign?.textContent.includes('failed to start')) fell = sign.textContent.trim();
      if (fell) throw new Error(fell);
      await nap(50);
    }
    if (api()) await api().execute('prefs.set', { key: 'hostSaveInPlace', value: true });
    tell('ready', '', api() ? 'live' : '');
    for (;;) { await nap(200); await ask().catch(() => {}); if (api()) await look(); }
  })().catch(e => tell('failed', '', String(e.message ?? e)));
})();
