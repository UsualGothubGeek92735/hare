(function () {
  if (window.__hareShortcutsInstalled) return;
  window.__hareShortcutsInstalled = true;

  function send(cmd, extra) {
    if (!window.ipc) return;
    window.ipc.postMessage(JSON.stringify(Object.assign({ cmd: cmd }, extra || {})));
  }

  window.addEventListener('keydown', function (event) {
    var ctrl = event.ctrlKey;
    var key = (event.key || '').toLowerCase();
    var alt = event.altKey;

    if (ctrl && key === 'l') { event.preventDefault(); send('focus-url'); }
    else if (ctrl && key === 'r') { event.preventDefault(); send('reload'); }
    else if (key === 'f5') { event.preventDefault(); send('reload'); }
    else if (ctrl && key === 'h') { event.preventDefault(); send('home'); }
    else if (ctrl && key === 'w') { event.preventDefault(); send('quit'); }
    else if (ctrl && (key === '+' || key === '=')) { event.preventDefault(); send('zoom-in'); }
    else if (ctrl && key === '-') { event.preventDefault(); send('zoom-out'); }
    else if (ctrl && key === '0') { event.preventDefault(); send('zoom-reset'); }
    else if (key === 'f12') { event.preventDefault(); send('dev-tools'); }
    else if (alt && key === 'arrowleft') { event.preventDefault(); send('back'); }
    else if (alt && key === 'arrowright') { event.preventDefault(); send('forward'); }
    else if (key === 'escape') { send('stop'); }
  }, true);
})();
