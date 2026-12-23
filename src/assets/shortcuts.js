(function () {
  if (window.__hareShortcutsInstalled) return;
  window.__hareShortcutsInstalled = true;

  // Injected per process. Page scripts cannot read this closure, and the
  // Rust side rejects page messages that do not carry it.
  var nonce = "__HARE_NONCE__";
  var stringify = JSON.stringify.bind(JSON);
  var assign = Object.assign;

  function send(cmd, extra) {
    if (!window.ipc) return;
    window.ipc.postMessage(stringify(assign({ cmd: cmd, nonce: nonce }, extra || {})));
  }

  window.addEventListener('keydown', function (event) {
    if (!event.isTrusted) return;

    var ctrl = event.ctrlKey;
    var key = (event.key || '').toLowerCase();
    var handled = true;

    if (ctrl && key === 'l') send('focus-url');
    else if (ctrl && key === 't') send('new-tab');
    else if (ctrl && key === 'w') send('close-tab');
    else if (ctrl && key === 'tab') send(event.shiftKey ? 'prev-tab' : 'next-tab');
    else if (ctrl && key === 'r') send('reload');
    else if (key === 'f5') send('reload');
    else if (ctrl && key === 'h') send('home');
    else if (ctrl && (key === '+' || key === '=')) send('zoom-in');
    else if (ctrl && key === '-') send('zoom-out');
    else if (ctrl && key === '0') send('zoom-reset');
    else if (ctrl && /^[1-9]$/.test(key)) send('select-tab-index', { index: Number(key) });
    else if (key === 'f12') send('dev-tools');
    else if (key === 'escape') send('stop');
    else handled = false;

    if (handled) event.preventDefault();
  }, true);
})();
