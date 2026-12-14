/* ZeroSpace Terminal phone page (from SpaceTerm) - phone front end for the Cardputer Zero shell */
(function () {
  "use strict";
  var $ = function (id) { return document.getElementById(id); };

  function store(k, v) {            // localStorage can be missing or throw
    try { if (v === undefined) return localStorage.getItem(k); localStorage.setItem(k, v); } catch (e) {}
    return null;
  }

  // ---------------- terminal ----------------
  var fontSize = parseInt(store("ct.font") || "14", 10) || 14;
  var term = window.spacetermTerm = new Terminal({
    fontSize: fontSize,
    fontFamily: 'ui-monospace, Menlo, Consolas, "DejaVu Sans Mono", monospace',
    cursorBlink: true,
    scrollback: 5000,
    theme: { background: "#000000", cursor: "#38d2e6", selectionBackground: "#38d2e655" }
  });
  var fit = new FitAddon.FitAddon();
  term.loadAddon(fit);
  term.open($("term"));

  var ws = null, connected = false, ended = false, ctrlArmed = false;

  function send(obj) {
    if (ws && ws.readyState === 1) ws.send(JSON.stringify(obj));
  }
  function type(text) {
    term.scrollToBottom();          // typing always jumps back to the newest output
    if (ended) { send({ t: "restart" }); ended = false; term.reset(); }
    send({ t: "i", d: text });
  }

  function refit() {
    try { fit.fit(); } catch (e) {}
    send({ t: "r", c: term.cols, r: term.rows });
  }

  term.onData(function (d) {
    if (ctrlArmed && d.length === 1) {
      var c = d.toLowerCase().charCodeAt(0);
      if (c >= 97 && c <= 122) d = String.fromCharCode(c - 96);
      setCtrl(false);
    }
    type(d);
  });

  function connect() {
    var proto = location.protocol === "https:" ? "wss://" : "ws://";
    ws = new WebSocket(proto + location.host + "/ws");
    ws.binaryType = "arraybuffer";
    var fresh = true;
    ws.onopen = function () {
      connected = true;
      $("dot").className = "dot on";
      refit();
    };
    ws.onmessage = function (ev) {
      if (typeof ev.data === "string") {
        var m = {};
        try { m = JSON.parse(ev.data); } catch (e) {}
        if (m.t === "x") {
          ended = true;
          term.write("\r\n\x1b[33m[shell closed - press any key or Run to start a new one]\x1b[0m\r\n");
        }
        return;
      }
      if (fresh) { term.reset(); fresh = false; }    // first message = replay of the screen
      term.write(new Uint8Array(ev.data));
    };
    ws.onclose = function () {
      if (connected) {
        term.write("\r\n\x1b[33m[disconnected - the phone page turns off when the Terminal is closed." +
                   " Reconnecting when it's back...]\x1b[0m\r\n");
      }
      connected = false;
      $("dot").className = "dot";
      setTimeout(function () {
        // session cookie gone (new code on the Cardputer)? go back to the login page
        fetch("/api/bank", { credentials: "same-origin" }).then(function (r) {
          if (r.status === 403) location.reload(); else connect();
        }).catch(function () { setTimeout(connect, 2000); });
      }, 1500);
    };
  }

  // ---------------- key bar ----------------
  var KEYS = {
    esc: "\x1b", tab: "\t", up: "\x1b[A", down: "\x1b[B", right: "\x1b[C", left: "\x1b[D",
    "^c": "\x03", "^d": "\x04", "^z": "\x1a", "^l": "\x0c"
  };
  function setCtrl(on) {
    ctrlArmed = on;
    $("ctrlkey").classList.toggle("armed", on);
  }
  $("keys").addEventListener("click", function (ev) {
    var b = ev.target.closest("button");
    if (!b) return;
    var k = b.getAttribute("data-k"), t = b.getAttribute("data-t");
    if (k === "ctrl") { setCtrl(!ctrlArmed); term.focus(); return; }
    if (k && KEYS[k]) {
      var s = KEYS[k];
      // full-screen apps (vim, less) use "application" arrow keys
      if (s.length === 3 && s[1] === "[" && term.modes && term.modes.applicationCursorKeysMode) {
        s = "\x1bO" + s[2];
      }
      type(s);
    } else if (t) {
      type(t);
    }
  });
  // keep the phone keyboard where it is when tapping the key bar
  $("keys").addEventListener("mousedown", function (ev) { ev.preventDefault(); });


  // ---------------- scrolling (finger swipe, buttons) ----------------
  // Normal shell: swipe / buttons move through the history (up to 5000 lines).
  // Full-screen apps (less, man, vim, htop) have no history, so the swipe
  // sends Up/Down keys and the buttons send Page Up / Page Down instead.
  var termEl = $("term");
  function fullScreenApp() { return term.buffer.active.type === "alternate"; }
  function rowHeight() {
    var scr = termEl.querySelector(".xterm-screen");
    return (scr && scr.clientHeight / term.rows) || fontSize * 1.2;
  }
  function arrow(up) {
    var s = up ? KEYS.up : KEYS.down;
    if (term.modes && term.modes.applicationCursorKeysMode) s = "\x1bO" + s[2];
    return s;
  }
  function scrollBy(lines) {
    if (!lines) return;
    if (fullScreenApp()) {
      var n = Math.min(Math.abs(lines), 5), s = "";
      for (var i = 0; i < n; i++) s += arrow(lines < 0);
      send({ t: "i", d: s });
    } else {
      term.scrollLines(lines);
    }
    updateLatest();
  }
  function scrollPage(dir) {
    if (fullScreenApp()) { send({ t: "i", d: dir < 0 ? "\x1b[5~" : "\x1b[6~" }); return; }
    term.scrollLines(dir * Math.max(1, term.rows - 2));
    updateLatest();
  }
  function updateLatest() {
    var b = term.buffer.active, up = b.baseY - b.viewportY;
    var btn = $("latest");
    if (up > 0 && !fullScreenApp()) {
      btn.textContent = "↓ Latest (" + up + " line" + (up === 1 ? "" : "s") + " down)";
      btn.hidden = false;
    } else {
      btn.hidden = true;
    }
  }
  term.onRender(updateLatest);
  term.onScroll(updateLatest);

  var tY = null, tStart = 0, moved = false, leftover = 0, speed = 0, lastT = 0, fling = 0;
  function stopFling() { if (fling) cancelAnimationFrame(fling); fling = 0; }
  termEl.addEventListener("touchstart", function (ev) {
    stopFling();
    if (ev.touches.length !== 1) { tY = null; return; }
    tY = tStart = ev.touches[0].clientY;
    moved = false; leftover = 0; speed = 0; lastT = ev.timeStamp;
  }, { passive: true, capture: true });
  termEl.addEventListener("touchmove", function (ev) {
    if (tY === null || ev.touches.length !== 1) return;
    var y = ev.touches[0].clientY;
    if (!moved && Math.abs(y - tStart) < 8) return;     // tiny wobble = still a tap
    moved = true;
    ev.preventDefault(); ev.stopPropagation();
    var dy = tY - y, dt = Math.max(1, ev.timeStamp - lastT);
    tY = y; lastT = ev.timeStamp;
    speed = 0.7 * (dy / dt) + 0.3 * speed;               // pixels per millisecond
    leftover += dy / rowHeight();
    var n = leftover < 0 ? Math.ceil(leftover) : Math.floor(leftover);
    leftover -= n;
    scrollBy(n);
  }, { passive: false, capture: true });
  termEl.addEventListener("touchend", function (ev) {
    if (tY === null) return;
    tY = null;
    if (!moved) return;                                  // a tap: let it open the keyboard
    ev.preventDefault(); ev.stopPropagation();
    if (fullScreenApp() || Math.abs(speed) < 0.3) return;
    // keep gliding after a quick flick, slowing down like a normal phone list
    var v = speed, last = performance.now();
    (function step(now) {
      var dt = now - last; last = now;
      leftover += v * dt / rowHeight();
      var n = leftover < 0 ? Math.ceil(leftover) : Math.floor(leftover);
      leftover -= n;
      scrollBy(n);
      v *= Math.pow(0.995, dt);
      fling = Math.abs(v) > 0.05 ? requestAnimationFrame(step) : 0;
    })(last);
  }, { passive: false, capture: true });

  termEl.addEventListener("touchcancel", function () { tY = null; }, { capture: true });

  function noFocusSteal(id) {   // tapping a scroll button shouldn't pop the keyboard up or down
    $(id).addEventListener("mousedown", function (ev) { ev.preventDefault(); });
  }
  ["pgup", "pgdn", "latest"].forEach(noFocusSteal);
  $("pgup").addEventListener("click", function () { scrollPage(-1); });
  $("pgdn").addEventListener("click", function () { scrollPage(1); });
  $("latest").addEventListener("click", function () { term.scrollToBottom(); updateLatest(); });

  // ---------------- command box ----------------
  var cmd = $("cmd");
  function grow() {
    if (document.body.classList.contains("bigbox")) { cmd.style.height = ""; return; }
    cmd.style.height = "auto";
    cmd.style.height = Math.max(84, Math.min(cmd.scrollHeight + 2, window.innerHeight * 0.4)) + "px";
  }
  cmd.addEventListener("input", function () { grow(); refit(); });
  $("bigbox").addEventListener("click", function () {
    var on = document.body.classList.toggle("bigbox");
    store("ct.bigbox", on ? "1" : "0");
    grow(); refit();
    cmd.focus();
  });
  if (store("ct.bigbox") === "1") document.body.classList.add("bigbox");
  $("clearbox").addEventListener("click", function () { cmd.value = ""; grow(); refit(); cmd.focus(); });

  function sendBox(withEnter) {
    var text = cmd.value.replace(/\r\n/g, "\n");
    if (!text) { if (withEnter) type("\r"); return; }
    var lines = text.replace(/\n+$/, "").split("\n").length;
    if (withEnter && lines > 1 && !confirm("This will run " + lines + " lines. Continue?")) return;
    if (ended) { send({ t: "restart" }); ended = false; term.reset(); }
    // term.paste() wraps it as a paste (bracketed paste) when the shell supports that
    term.paste(text.replace(/\n+$/, ""));
    if (withEnter) type("\r");
    cmd.value = "";
    grow();
    refit();
  }
  $("bar").addEventListener("submit", function (ev) { ev.preventDefault(); sendBox(true); });
  $("insert").addEventListener("click", function () { sendBox(false); });
  cmd.addEventListener("keydown", function (ev) {
    // Enter runs; Shift+Enter makes a new line in the box
    if (ev.key === "Enter" && !ev.shiftKey && !ev.isComposing) { ev.preventDefault(); sendBox(true); }
  });

  // ---------------- copy bank ----------------
  function toast(msg) {
    var t = $("toast");
    t.textContent = msg;
    t.hidden = false;
    clearTimeout(toast.timer);
    toast.timer = setTimeout(function () { t.hidden = true; }, 1800);
  }
  function api(path, body) {
    return fetch(path, {
      method: body ? "POST" : "GET", credentials: "same-origin",
      headers: body ? { "Content-Type": "application/json" } : {},
      body: body ? JSON.stringify(body) : undefined
    }).then(function (r) {
      if (r.status === 403) { location.reload(); throw new Error("logged out"); }
      return r.json();
    });
  }
  function loadBank() {
    api("/api/bank").then(function (list) {
      var ul = $("banklist");
      ul.textContent = "";
      if (!list.length) {
        var li = document.createElement("li");
        li.className = "empty";
        li.textContent = "Empty. Type something in the box and tap ☆ to save it.";
        ul.appendChild(li);
        return;
      }
      list.forEach(function (e) {
        var li = document.createElement("li");
        var tag = document.createElement("span");
        tag.className = "tag" + (e.new ? " new" : e.pinned ? " pin" : "");
        tag.textContent = e.new ? "new" : (e.pinned ? "★ " : "") + e.uses + "x";
        var txt = document.createElement("span");
        txt.className = "txt";
        txt.textContent = e.text;
        var del = document.createElement("button");
        del.textContent = "✕";
        del.title = "Delete";
        li.appendChild(tag); li.appendChild(txt); li.appendChild(del);
        txt.addEventListener("click", function () {
          cmd.value = e.text; grow(); refit();
          api("/api/bank/use", { id: e.id });
          closeDrawers();
          cmd.focus();
        });
        tag.addEventListener("click", function () {
          api("/api/bank/pin", { id: e.id }).then(loadBank);
        });
        del.addEventListener("click", function () {
          if (confirm("Delete this entry?")) api("/api/bank/delete", { id: e.id }).then(loadBank);
        });
        ul.appendChild(li);
      });
    }).catch(function () {});
  }
  $("save").addEventListener("click", function () {
    var text = cmd.value.replace(/\n+$/, "");
    if (!text) { toast("Type or paste something first"); return; }
    api("/api/bank/add", { text: text }).then(function (r) {
      toast(r.ok ? "Saved - press Ctrl+V on the Cardputer" : "Too big to save");
      if (!$("bank").hidden) loadBank();
    }).catch(function () {});
  });

  // ---------------- screen as text (for copying) ----------------
  function screenText() {
    var buf = term.buffer.active, out = [], cur = "";
    for (var i = 0; i < buf.length; i++) {
      var line = buf.getLine(i);
      if (!line) continue;
      var next = buf.getLine(i + 1);
      cur += line.translateToString(!(next && next.isWrapped));
      if (!(next && next.isWrapped)) { out.push(cur); cur = ""; }
    }
    while (out.length && !out[out.length - 1]) out.pop();
    return out.join("\n");
  }
  function copyText(text) {
    var ta = $("screentext");
    var sel = ta.selectionEnd > ta.selectionStart ? ta.value.slice(ta.selectionStart, ta.selectionEnd) : "";
    text = text || sel || ta.value;
    if (navigator.clipboard && window.isSecureContext) {
      navigator.clipboard.writeText(text).then(function () { toast("Copied"); });
      return;
    }
    // plain http: use the old copy command on a selected text box
    ta.focus();
    if (!sel) ta.select();
    var ok = false;
    try { ok = document.execCommand("copy"); } catch (e) {}
    toast(ok ? "Copied" : "Long-press the text and choose Copy");
  }
  $("copyall").addEventListener("click", function () { copyText(""); });

  // ---------------- drawers / header ----------------
  function closeDrawers() {
    $("bank").hidden = true;
    $("textview").hidden = true;
  }
  document.querySelectorAll(".drawer .close").forEach(function (b) {
    b.addEventListener("click", closeDrawers);
  });
  $("bankbtn").addEventListener("click", function () {
    var open = !$("bank").hidden;
    closeDrawers();
    if (!open) { $("bank").hidden = false; loadBank(); }
  });
  $("textbtn").addEventListener("click", function () {
    var open = !$("textview").hidden;
    closeDrawers();
    if (!open) {
      var ta = $("screentext");
      ta.value = screenText();
      $("textview").hidden = false;
      ta.scrollTop = ta.scrollHeight;
    }
  });
  function setFont(n) {
    fontSize = Math.max(9, Math.min(24, n));
    term.options.fontSize = fontSize;
    store("ct.font", String(fontSize));
    refit();
  }
  $("smaller").addEventListener("click", function () { setFont(fontSize - 1); });
  $("bigger").addEventListener("click", function () { setFont(fontSize + 1); });

  // keep the terminal sized to the visible area (phone keyboard opening/closing)
  function onViewport() {
    if (window.visualViewport) document.body.style.height = window.visualViewport.height + "px";
    refit();
  }
  window.addEventListener("resize", onViewport);
  if (window.visualViewport) window.visualViewport.addEventListener("resize", onViewport);

  onViewport();
  connect();
})();
