// The pages' behaviour: the sidebar, search, the graph, themes, spoilers and maximized images.
// `HAKO` (nav.js) has the sidebar's contents. `HAKO_SEARCH` (search.js), `HAKO_GRAPH` (graph.js) and
// `HAKO_WASM` (wasm.js), Hako's own code for these two, are loaded once they're needed.
(() => {
  'use strict';
  const doc = document.documentElement;
  const root = doc.dataset.root;
  const $ = (id) => document.getElementById(id);

  /** An element with attributes and children; children that are strings are text. */
  function el(tag, attrs, ...children) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs || {})) {
      if (v !== undefined && v !== false) e.setAttribute(k, v === true ? '' : v);
    }
    e.append(...children);
    return e;
  }

  function icon(name) {
    const t = document.createElement('template');
    t.innerHTML = HAKO.icons[name];
    return t.content.firstChild;
  }

  // Storage may be off, or full.
  function load(key) {
    try { return localStorage.getItem(key); } catch { return null; }
  }
  function store(key, value) {
    try {
      if (value === null) localStorage.removeItem(key);
      else localStorage.setItem(key, value);
    } catch { /* It just isn't remembered. */ }
  }

  // --- Sidebar -------------------------------------------------------------------------------

  const openKey = `hako-open:${HAKO.name}`;
  let open;
  try { open = new Set(JSON.parse(load(openKey))); } catch { open = new Set(); }
  const page = doc.dataset.page;

  function hasPage(folder) {
    return folder.notes.some((n) => n[1] === page) || folder.folders.some((f) => hasPage(f.in));
  }

  function rows(folder, depth) {
    const out = [];
    for (const f of folder.folders) {
      // The open note's folders show it.
      if (hasPage(f.in)) open.add(f.path);
      const isOpen = open.has(f.path);
      const inside = el('div', { hidden: !isOpen }, ...rows(f.in, depth + 1));
      const button = el('button',
        { class: 'it', style: `--d:${depth}`, 'aria-expanded': String(isOpen), 'data-path': f.path },
        icon('chevron'), icon('folder'), el('span', {}, f.name));
      button.onclick = () => expand(button, inside.hidden);
      out.push(button, inside);
    }
    for (const [title, path, url] of folder.notes) {
      out.push(el('a',
        { class: 'it', style: `--d:${depth}`, href: root + url, 'aria-current': path === page && 'page' },
        el('span', {}, title)));
    }
    return out;
  }

  function expand(button, on) {
    button.setAttribute('aria-expanded', String(on));
    button.nextSibling.hidden = !on;
    if (on) open.add(button.dataset.path);
    else open.delete(button.dataset.path);
    store(openKey, JSON.stringify([...open]));
  }

  const tree = $('tree');
  tree.append(...rows(HAKO.tree, 0));
  if (!tree.firstChild) tree.append(el('p', { class: 'none' }, 'No notes yet'));
  if (HAKO.tags.length) {
    tree.append(el('h2', {}, 'TAGS'), el('div', { id: 'tags' }, ...HAKO.tags.map(([tag, n]) => {
      const b = el('button', {}, `#${tag}`, el('i', {}, String(n)));
      b.onclick = () => openSearch(`#${tag} `);
      return b;
    })));
  }
  // It stays scrolled where it was from page to page.
  try {
    tree.scrollTop = sessionStorage.getItem('hako-scroll') || 0;
    addEventListener('pagehide', () => sessionStorage.setItem('hako-scroll', tree.scrollTop));
  } catch { /* Then it starts at the top. */ }
  tree.querySelector('[aria-current]')?.scrollIntoView({ block: 'nearest' });

  const narrow = matchMedia('(max-width: 720px)');
  function showSide(on) {
    if (narrow.matches) return doc.classList.toggle('peek', on);
    if (on) delete doc.dataset.side;
    else doc.dataset.side = 'closed';
    store('hako-side', on ? null : 'closed');
  }
  function sideShown() {
    return narrow.matches ? doc.classList.contains('peek') : doc.dataset.side !== 'closed';
  }

  function reveal(path) {
    showSide(true);
    let at = '';
    let button;
    for (const part of path.split('/')) {
      at = at ? `${at}/${part}` : part;
      button = [...tree.querySelectorAll('button[data-path]')].find((b) => b.dataset.path === at);
      if (!button) return;
      expand(button, true);
    }
    button.scrollIntoView({ block: 'center' });
    flash(button);
  }

  function flash(e) {
    e.classList.add('flash');
    setTimeout(() => e.classList.remove('flash'), 1400);
  }

  // --- Theme ---------------------------------------------------------------------------------

  const systemDark = matchMedia('(prefers-color-scheme: dark)');
  function toggleTheme() {
    const system = systemDark.matches ? 'dark' : 'light';
    const next = (doc.dataset.theme || system) === 'dark' ? 'light' : 'dark';
    // Back at the browser's setting, it's followed again.
    if (next === system) delete doc.dataset.theme;
    else doc.dataset.theme = next;
    store('hako-theme', next === system ? null : next);
    graph?.draw();
  }

  // --- Hako's own code -----------------------------------------------------------------------

  function script(name) {
    return new Promise((done, fail) => {
      const s = el('script', { src: `${root}hako/${name}.js` });
      s.onload = done;
      s.onerror = () => { s.remove(); fail(new Error(`${name}.js is missing`)); };
      document.head.append(s);
    });
  }

  let wasm;
  /** `hako-wasm`, with functions to pass text or JSON to it and to read JSON from it. */
  function loadWasm() {
    wasm ||= script('wasm').then(async () => {
      const bytes = Uint8Array.from(atob(HAKO_WASM), (c) => c.charCodeAt(0));
      const x = (await WebAssembly.instantiate(bytes)).instance.exports;
      return {
        ...x,
        pass(what) {
          const b = new TextEncoder().encode(typeof what === 'string' ? what : JSON.stringify(what));
          const at = x.alloc(b.length);
          new Uint8Array(x.memory.buffer, at, b.length).set(b);
          return [at, b.length];
        },
        json: (n) => JSON.parse(new TextDecoder().decode(new Uint8Array(x.memory.buffer, x.results(), n))),
      };
    });
    wasm.catch(() => { wasm = undefined; });
    return wasm;
  }

  // --- Search --------------------------------------------------------------------------------

  let searcher;
  /** The function that searches, once what it needs is there. */
  function loadSearch() {
    searcher ||= Promise.all([loadWasm(), script('search')]).then(([wasm]) => {
      if (!wasm.load(...wasm.pass(HAKO_SEARCH.index))) throw new Error('bad index');
      return (query) => wasm.json(wasm.search(...wasm.pass(query)));
    });
    searcher.catch(() => { searcher = undefined; });
    return searcher;
  }

  let dialog;
  let input;
  let hits;
  let count;
  let sel = 0;
  let found = [];

  function buildSearch() {
    input = el('input', {
      type: 'text', 'aria-label': 'Search notes', role: 'combobox', 'aria-controls': 'hits', 'aria-expanded': 'true',
      placeholder: 'Search notes…   #tag filters by tag, / finds folders', autocomplete: 'off', spellcheck: 'false',
    });
    hits = el('div', { id: 'hits', role: 'listbox', 'aria-label': 'Results' });
    count = el('span');
    dialog = el('dialog', { id: 'find', 'aria-label': 'Search' },
      el('div', { class: 'head' }, icon('search'), input), hits,
      el('div', { class: 'foot' }, el('span', {}, '↑↓ to move  ·  Enter to open  ·  Esc to close'), count));
    dialog.onclick = (e) => { if (e.target === dialog) dialog.close(); };
    input.oninput = () => { sel = 0; search(); };
    input.onkeydown = (e) => {
      if (e.isComposing) return;
      const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (step && found.length) {
        e.preventDefault();
        select((sel + step + found.length) % found.length);
      } else if (e.key === 'Enter' && found.length) {
        e.preventDefault();
        found[sel].go();
      }
    };
    document.body.append(dialog);
  }

  function openSearch(query) {
    if (!dialog) buildSearch();
    doc.classList.remove('peek');
    input.value = query;
    sel = 0;
    if (!dialog.open) dialog.showModal();
    input.focus();
    search();
  }

  function select(i) {
    found[sel]?.row.setAttribute('aria-selected', 'false');
    sel = i;
    found[sel].row.setAttribute('aria-selected', 'true');
    found[sel].row.scrollIntoView({ block: 'nearest' });
    input.setAttribute('aria-activedescendant', `hit-${sel}`);
  }

  /** `text` with the characters at `at` marked. */
  function marked(tag, text, at) {
    const out = el(tag);
    const on = new Set(at);
    let run = '';
    let was = false;
    const end = () => { if (run) out.append(was ? el('mark', {}, run) : run); run = ''; };
    [...text].forEach((c, i) => {
      if (on.has(i) !== was) { end(); was = !was; }
      run += c;
    });
    end();
    return out;
  }

  async function search() {
    let run;
    try {
      run = await loadSearch();
    } catch (e) {
      hits.replaceChildren(el('p', { class: 'none' }, `Search doesn't work here: ${e.message}`));
      return;
    }
    const query = input.value;
    const { notes, folders, lines } = run(query);
    const { index, pages } = HAKO_SEARCH;
    if (folders) {
      found = folders.map((f) => ({
        row: el('div', {}, el('div', {}, icon('folder'), marked('b', f.path, f.hits),
          el('small', {}, f.count === 1 ? '1 note' : `${f.count} notes`))),
        go() { dialog.close(); reveal(f.path); },
      }));
      count.textContent = `${index.folders.length} folders`;
    } else {
      found = notes.map((h, i) => {
        const n = index.notes[h.note];
        const head = el('div', {}, icon('note'), marked('b', n.title, h.title_hits));
        const cut = n.rel.lastIndexOf('/');
        if (cut > 0) head.append(el('small', {}, n.rel.slice(0, cut)));
        if (n.tags.length) {
          head.append(el('small', { class: 'tag' }, n.tags.slice(0, 3).map((t) => `#${t}`).join(' ')));
        }
        const row = el('div', {}, head);
        if (h.snippet) row.append(marked('p', ...h.snippet));
        const line = lines[i];
        return {
          row,
          go() {
            dialog.close();
            location.href = root + pages[h.note] + (line === null ? '' : `#L${line + 1}`);
          },
        };
      });
      count.textContent = `${index.notes.length} notes`;
    }
    found.forEach((f, i) => {
      f.row.className = 'hit';
      f.row.id = `hit-${i}`;
      f.row.setAttribute('role', 'option');
      f.row.setAttribute('aria-selected', 'false');
      f.row.onclick = f.go;
    });
    hits.replaceChildren(...found.map((f) => f.row));
    if (found.length) {
      select(Math.min(sel, found.length - 1));
    } else {
      input.removeAttribute('aria-activedescendant');
      const none = folders
        ? (index.folders.length ? 'No folders match' : 'No folders yet')
        : (query.trim() ? 'Nothing found.' : 'No notes yet');
      hits.append(el('p', { class: 'none' }, none));
    }
  }

  // --- Graph ---------------------------------------------------------------------------------

  let graph;
  /** Shows the graph instead of the note while the address ends in `#graph`. */
  function showGraph() {
    const on = location.hash === '#graph';
    doc.classList.toggle('graph', on);
    $('toggle-graph').setAttribute('aria-pressed', String(on));
    if (!on) return;
    doc.classList.remove('peek');
    graph ||= buildGraph();
    graph.open();
  }

  function toggleGraph() {
    if (location.hash !== '#graph') {
      location.hash = 'graph';
      return;
    }
    history.replaceState(null, '', location.pathname + location.search);
    showGraph();
  }

  /** `a` with `share` of `b` in it, both like `#a1b2c3`. */
  function mix(a, b, share) {
    const part = (c, i) => parseInt(c.slice(i, i + 2), 16);
    return `rgb(${[1, 3, 5].map((i) => Math.round(part(a, i) * (1 - share) + part(b, i) * share))})`;
  }

  /** Where `query` occurs in `text`, ignoring case, as `[start, end]` pairs (as in `find.rs`). */
  function occurrences(text, query) {
    const wanted = [...query].flatMap((c) => [...c.toLowerCase()]);
    // The lowercased characters, each with the part of the text it comes from.
    const chars = [];
    let i = 0;
    for (const c of text) {
      for (const l of c.toLowerCase()) chars.push([l, i, i + c.length]);
      i += c.length;
    }
    const out = [];
    for (let k = 0; wanted.length && k + wanted.length <= chars.length;) {
      if (wanted.every((c, n) => chars[k + n][0] === c)) {
        out.push([chars[k][1], chars[k + wanted.length - 1][2]]);
        k += wanted.length;
      } else k += 1;
    }
    return out;
  }

  /** White, or near-black on a light colour, so text on it stays readable. */
  function inkOn(color) {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16));
    return 0.299 * r + 0.587 * g + 0.114 * b > 150 ? '#1c1c1f' : '#ffffff';
  }

  /** The graph, drawn as the app does (`ui/graph.rs`); `hako-wasm` lays it out. */
  function buildGraph() {
    const canvas = el('canvas', { role: 'img', 'aria-label': 'Graph of the notes and their links' });
    const count = el('small');
    const scopes = ['All notes', 'This note'].map((name, i) => {
      const b = el('button', { 'aria-pressed': String(i === 0) }, name);
      b.onclick = () => {
        local = i === 1;
        pan = [0, 0];
        scopes.forEach((s, k) => s.setAttribute('aria-pressed', String(k === i)));
        layOut();
      };
      return b;
    });
    $('crumbs').after(el('div', { id: 'graph-top' }, el('b', {}, 'Graph'), count,
      el('div', { class: 'scope', role: 'group', 'aria-label': 'Graph scope' }, ...scopes)));
    const query = el('input', {
      'aria-label': 'Find in graph', placeholder: 'Find in graph', autocomplete: 'off', spellcheck: 'false',
    });
    const result = el('small', { role: 'status' });
    const button = (name, label, f) => {
      const b = el('button', { class: 'btn', title: label, 'aria-label': label }, icon(name));
      b.onclick = f;
      return b;
    };
    const bar = el('div', { id: 'graph-find', role: 'search', hidden: true }, query, result,
      button('up', 'Previous match (Shift+Enter)', () => step(-1)),
      button('down', 'Next match (Enter)', () => step(1)),
      button('close', 'Close (Esc)', () => closeFind()));
    const box = el('div', { id: 'graph' }, canvas, bar);
    $('pane').append(box);
    const ctx = canvas.getContext('2d');

    let x; // hako-wasm
    let nodes = [];
    let edges = [];
    let at = [];
    let current = -1; // The open note's node.
    let hover = -1;
    let local = false;
    let pan = [0, 0];
    let zoom = 1;
    let size = [0, 0];
    let frame = 0;
    // While finding: the matching nodes by title, where in their titles, and the current one.
    let matches = [];
    let marks = new Map();
    let match = -1;
    let matchNote = -1; // Its note, to stay on it when the matches change.

    async function open() {
      closeFind();
      pan = [0, 0];
      zoom = 1;
      if (!x) {
        try {
          [x] = await Promise.all([loadWasm(), script('graph')]);
        } catch (e) {
          x = undefined;
          count.textContent = `The graph doesn't work here: ${e.message}`;
          return;
        }
      }
      layOut();
    }

    function layOut() {
      if (!x) return;
      const here = HAKO_GRAPH.paths.indexOf(page);
      const near = local && here >= 0 ? here : null;
      ({ nodes, edges } = x.json(x.graph(...x.pass({ links: HAKO_GRAPH.links, near }))));
      current = nodes.findIndex((n) => n[0] === here);
      point(-1);
      search();
      count.textContent = `${nodes.length} notes · ${edges.length} links`;
      draw();
    }

    function draw() {
      frame ||= requestAnimationFrame(() => {
        frame = 0;
        if (!x || !doc.classList.contains('graph')) return;
        const moves = x.graph_step();
        at = new Float32Array(x.memory.buffer, x.graph_places(), nodes.length * 2).slice();
        paint();
        if (moves) draw();
      });
    }

    /** Finds the notes on the graph with the bar's text in their titles. */
    function search() {
      marks = new Map();
      if (!bar.hidden) {
        nodes.forEach(([note], k) => {
          const found = occurrences(HAKO_GRAPH.titles[note], query.value);
          if (found.length) marks.set(k, found);
        });
      }
      const title = (k) => HAKO_GRAPH.titles[nodes[k][0]].toLowerCase();
      matches = [...marks.keys()].sort((a, b) => {
        const [s, t] = [title(a), title(b)];
        return s < t ? -1 : Number(s > t);
      });
      match = matches.findIndex((k) => nodes[k][0] === matchNote);
      if (match < 0 && matches.length) match = 0;
      result.textContent = matches.length ? `${match + 1}/${matches.length}` : (query.value && 'No results');
      draw();
    }

    /** Goes some matches further, starting over past the last. Moves the graph if it's out of view. */
    function step(by) {
      if (!matches.length) return;
      match = (match + by + matches.length) % matches.length;
      const k = matches[match];
      matchNote = nodes[k][0];
      result.textContent = `${match + 1}/${matches.length}`;
      if (at.length === nodes.length * 2) {
        const [sx, sy] = toScreen(k);
        const seen = sx > 64 && sx < size[0] - 64 && sy > 64 && sy < size[1] - 32;
        if (!seen) pan = [-at[k * 2], -at[k * 2 + 1]];
      }
      draw();
    }

    function openFind() {
      bar.hidden = false;
      query.focus();
      query.select();
      search();
      step(0);
    }

    /** Closes the bar; false if it wasn't open. */
    function closeFind() {
      if (bar.hidden) return false;
      bar.hidden = true;
      matchNote = -1;
      search();
      return true;
    }

    query.oninput = () => {
      search();
      step(0);
    };
    query.onkeydown = (e) => {
      const by = { Enter: e.shiftKey ? -1 : 1, ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (!by || e.isComposing) return;
      e.preventDefault();
      step(by);
    };

    const toScreen = (k) => [0, 1].map((i) => size[i] / 2 + (at[k * 2 + i] + pan[i]) * zoom);
    const radius = (k) => nodes[k][1] * Math.sqrt(zoom);

    function paint() {
      const style = getComputedStyle(doc);
      const [text, accent] = ['--text', '--accent'].map((c) => style.getPropertyValue(c).trim());
      const dark = style.colorScheme === 'dark';
      const scale = devicePixelRatio || 1;
      const [w, h] = size.map((s) => Math.round(s * scale));
      if (canvas.width !== w || canvas.height !== h) [canvas.width, canvas.height] = [w, h];
      ctx.setTransform(scale, 0, 0, scale, 0, 0);
      ctx.clearRect(0, 0, ...size);

      const found = match >= 0 ? matches[match] : -1;
      const focus = hover >= 0 ? hover : (found >= 0 ? found : current);
      // Only the matches stand out while finding, unless the pointer asks for a note's neighbours.
      const spreads = hover >= 0 || found < 0;
      const near = new Set([focus]);
      ctx.lineCap = 'round';
      for (const [a, b] of edges) {
        const lit = a === focus || b === focus;
        if (lit && spreads) near.add(a).add(b);
        ctx.globalAlpha = lit ? 0.7 : (dark ? 0.16 : 0.14);
        ctx.strokeStyle = lit ? accent : text;
        ctx.lineWidth = lit ? 1.6 : 1;
        ctx.beginPath();
        ctx.moveTo(...toScreen(a));
        ctx.lineTo(...toScreen(b));
        ctx.stroke();
      }

      const labels = zoom >= 0.75 && nodes.length <= 400;
      const litFill = mix(accent, text, 0.35);
      ctx.font = `450 11.5px ${getComputedStyle(document.body).fontFamily}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'top';
      nodes.forEach(([note], k) => {
        const [sx, sy] = toScreen(k);
        if (sx < -100 || sy < -100 || sx > size[0] + 100 || sy > size[1] + 100) return;
        const r = radius(k);
        const lit = near.has(k) || marks.has(k);
        const strong = k === current || k === found;
        const dim = focus >= 0 && !lit;
        ctx.globalAlpha = lit || strong ? 1 : (dim ? 0.25 : 0.5);
        ctx.fillStyle = strong ? accent : (lit ? litFill : text);
        ctx.beginPath();
        ctx.arc(sx, sy, r, 0, 7);
        ctx.fill();
        if (strong) {
          ctx.globalAlpha = 0.3;
          ctx.strokeStyle = accent;
          ctx.lineWidth = 3;
          ctx.beginPath();
          ctx.arc(sx, sy, r + 1.5, 0, 7);
          ctx.stroke();
        }
        if (labels || lit) {
          const title = short(HAKO_GRAPH.titles[note]);
          const top = sy + r + 5;
          const parts = marks.get(k) || [];
          const alpha = strong || k === focus || marks.has(k) ? 1 : (dim ? 0.3 : 0.62);
          // The current match is solid, with its text drawn anew on top.
          if (k !== found) for (const p of parts) highlight(title, p, sx, top, accent, dark ? 0.4 : 0.28);
          ctx.globalAlpha = alpha;
          ctx.fillStyle = text;
          ctx.fillText(title, sx, top);
          if (k === found) for (const p of parts) highlight(title, p, sx, top, accent, 1, inkOn(accent));
        }
      });
      ctx.globalAlpha = 1;
    }

    /** Marks part of a label centred on `x`, and draws the text there again if it has an `ink`. */
    function highlight(title, [from, to], x, top, color, alpha, ink) {
      const part = title.slice(from, to);
      if (!part) return; // Cut off.
      const left = x - ctx.measureText(title).width / 2 + ctx.measureText(title.slice(0, from)).width;
      ctx.globalAlpha = alpha;
      ctx.fillStyle = color;
      ctx.beginPath();
      ctx.roundRect(left - 1, top - 2, ctx.measureText(part).width + 2, 15, 2);
      ctx.fill();
      if (!ink) return;
      ctx.fillStyle = ink;
      ctx.textAlign = 'left';
      ctx.fillText(part, left, top);
      ctx.textAlign = 'center';
    }

    /** `title`, cut to the width labels have. */
    function short(title) {
      if (ctx.measureText(title).width <= 160) return title;
      const chars = [...title];
      while (chars.length && ctx.measureText(`${chars.join('')}…`).width > 160) chars.pop();
      return `${chars.join('')}…`;
    }

    /** Highlights a node and its links, or with -1 those of the open note. */
    function point(k) {
      if (k === hover) return;
      hover = k;
      canvas.style.cursor = k >= 0 ? 'pointer' : '';
      draw();
    }

    const place = (e) => {
      const r = canvas.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    /** The node at a point; fingers get some more room. */
    function nodeAt([px, py], touch) {
      for (let k = nodes.length - 1; k >= 0; k--) {
        const [sx, sy] = toScreen(k);
        if (Math.hypot(px - sx, py - sy) <= Math.max(radius(k) + 1, touch ? 18 : 0)) return k;
      }
      return -1;
    }

    /** Zooms, keeping what's at a point where it is. */
    function zoomTo(to, point) {
      to = Math.min(Math.max(to, 0.2), 4);
      pan = pan.map((p, i) => p + (point[i] - size[i] / 2) * (1 / to - 1 / zoom));
      zoom = to;
      draw();
    }

    const fingers = new Map();
    let held = -1;
    let grab = [0, 0]; // From the pointer to the held node's middle.
    let moved = 0;
    const spread = () => {
      const [a, b] = [...fingers.values()];
      return Math.hypot(a[0] - b[0], a[1] - b[1]) || 1;
    };
    const letGo = () => {
      if (held >= 0) x.graph_release(held);
      held = -1;
      draw();
    };
    canvas.onpointerdown = (e) => {
      if (e.button || !x) return;
      const p = place(e);
      canvas.setPointerCapture(e.pointerId);
      fingers.set(e.pointerId, p);
      if (fingers.size > 1) {
        // Two fingers zoom, whatever they're on.
        moved = Infinity;
        letGo();
        return;
      }
      moved = 0;
      held = nodeAt(p, e.pointerType === 'touch');
      if (held >= 0) grab = toScreen(held).map((s, i) => s - p[i]);
    };
    canvas.onpointermove = (e) => {
      const now = place(e);
      const was = fingers.get(e.pointerId);
      if (!was) {
        point(nodeAt(now));
        return;
      }
      moved += Math.abs(now[0] - was[0]) + Math.abs(now[1] - was[1]);
      const before = fingers.size === 2 && spread();
      fingers.set(e.pointerId, now);
      if (before) {
        zoomTo(zoom * spread() / before, now);
      } else if (held >= 0) {
        if (moved > 4) {
          x.graph_drag(held, ...now.map((n, i) => (n + grab[i] - size[i] / 2) / zoom - pan[i]));
        }
        draw();
      } else {
        pan = pan.map((p, i) => p + (now[i] - was[i]) / zoom);
        draw();
      }
    };
    canvas.onpointerup = (e) => {
      if (!fingers.delete(e.pointerId)) return;
      const on = moved <= 4 ? held : -1;
      letGo();
      if (on >= 0) go(on, e.metaKey || e.ctrlKey);
    };
    canvas.onpointercancel = (e) => {
      if (fingers.delete(e.pointerId)) letGo();
    };
    canvas.onpointerleave = () => {
      if (!fingers.size) point(-1);
    };
    canvas.addEventListener('wheel', (e) => {
      e.preventDefault();
      // Lines are coarser than pixels, and pinching a touchpad gives small steps.
      const dy = e.deltaY * (e.deltaMode ? 16 : 1) * (e.ctrlKey ? 4 : 1);
      zoomTo(zoom * Math.exp(-dy * 0.0025), place(e));
    }, { passive: false });

    function go(k, newTab) {
      const url = root + HAKO_GRAPH.pages[nodes[k][0]];
      if (newTab) window.open(url, '_blank');
      else if (k === current) toggleGraph();
      else location.href = url;
    }

    new ResizeObserver(() => {
      size = [box.clientWidth, box.clientHeight];
      // Right away: a canvas that changes its size is empty.
      if (at.length) paint();
      draw();
    }).observe(box);
    systemDark.addEventListener('change', draw);
    return { open, draw, openFind, closeFind };
  }

  // --- Note ----------------------------------------------------------------------------------

  /** Scrolls to the line a search result is on (`#L12`), or the last one before it that shows. */
  function jump() {
    const n = Number(/^#L(\d+)$/.exec(location.hash)?.[1]);
    if (!n) return;
    let to;
    for (const e of document.querySelectorAll('.body [id^=L]')) {
      if (Number(e.id.slice(1)) > n) break;
      to = e;
    }
    if (!to) return;
    to.scrollIntoView({ block: 'center' });
    flash(to);
  }

  function spoiler(at, on) {
    for (const e of document.querySelectorAll(`.sp[data-s="${at}"]`)) {
      e.classList.toggle('open', on);
      if (on) {
        e.removeAttribute('role');
        e.removeAttribute('tabindex');
        e.removeAttribute('aria-label');
      } else {
        e.setAttribute('role', 'button');
        e.setAttribute('tabindex', '0');
        e.setAttribute('aria-label', 'Show spoiler');
      }
    }
  }

  async function copy(button) {
    const code = button.dataset.code;
    try {
      await navigator.clipboard.writeText(code);
    } catch {
      // Not allowed on pages that aren't served securely.
      const t = el('textarea', { style: 'position:fixed;opacity:0' });
      t.value = code;
      document.body.append(t);
      t.select();
      document.execCommand('copy');
      t.remove();
    }
    button.classList.add('ok');
    setTimeout(() => button.classList.remove('ok'), 1500);
  }

  /** Shows an image over the page. The wheel, pinching or a click zooms, dragging moves. */
  function maximize(img) {
    const big = el('img', { src: img.src, alt: img.alt, draggable: 'false' });
    const box = el('dialog', { id: 'light', 'aria-label': img.alt || 'Image' }, big);
    const [iw, ih] = [img.naturalWidth || img.clientWidth, img.naturalHeight || img.clientHeight];
    let zoom = 1;
    let pan = [0, 0];
    const room = () => [innerWidth - 96, innerHeight - 96];
    const fit = () => Math.max(Math.min(room()[0] / iw, room()[1] / ih), 0.01);
    function draw() {
      const s = fit() * zoom;
      const size = [iw * s, ih * s];
      pan = pan.map((p, i) => {
        const most = Math.max((size[i] - room()[i]) / 2, 0);
        return Math.min(Math.max(p, -most), most);
      });
      big.style.cssText = `width:${size[0]}px;height:${size[1]}px;` +
        `transform:translate(calc(-50% + ${pan[0]}px),calc(-50% + ${pan[1]}px))`;
      box.classList.toggle('zoomed', zoom > 1.001);
    }
    /** Zooms, keeping what's at the pointer where it is. */
    function zoomTo(to, x, y) {
      to = Math.min(Math.max(to, 1), Math.max(4 / fit(), 8));
      const at = [x - innerWidth / 2, y - innerHeight / 2];
      pan = pan.map((p, i) => at[i] - (at[i] - p) * to / zoom);
      zoom = to;
      draw();
    }
    const fingers = new Map();
    let moved = 0;
    const spread = () => {
      const [a, b] = [...fingers.values()];
      return Math.hypot(a[0] - b[0], a[1] - b[1]) || 1;
    };
    big.onpointerdown = (e) => {
      e.preventDefault();
      if (!fingers.size) moved = 0;
      big.setPointerCapture(e.pointerId);
      fingers.set(e.pointerId, [e.clientX, e.clientY]);
    };
    big.onpointermove = (e) => {
      const was = fingers.get(e.pointerId);
      if (!was) return;
      const now = [e.clientX, e.clientY];
      moved += Math.abs(now[0] - was[0]) + Math.abs(now[1] - was[1]);
      if (fingers.size === 2) {
        const before = spread();
        fingers.set(e.pointerId, now);
        zoomTo(zoom * spread() / before, e.clientX, e.clientY);
      } else {
        fingers.set(e.pointerId, now);
        pan = pan.map((p, i) => p + now[i] - was[i]);
        draw();
      }
    };
    big.onpointerup = (e) => {
      fingers.delete(e.pointerId);
      if (!fingers.size && moved <= 4) zoomTo(zoom > 1.001 ? 1 : 2.5, e.clientX, e.clientY);
    };
    big.onpointercancel = (e) => fingers.delete(e.pointerId);
    box.onclick = (e) => { if (e.target === box) box.close(); };
    box.addEventListener('wheel', (e) => {
      e.preventDefault();
      zoomTo(zoom * Math.exp(-e.deltaY * 0.005), e.clientX, e.clientY);
    }, { passive: false });
    addEventListener('resize', draw);
    box.onclose = () => { removeEventListener('resize', draw); box.remove(); };
    document.body.append(box);
    draw();
    box.showModal();
  }

  // --- Events --------------------------------------------------------------------------------

  document.addEventListener('click', (e) => {
    const on = (s) => e.target.closest(s);
    const covered = on('.sp:not(.open)');
    if (covered) {
      e.preventDefault();
      spoiler(covered.dataset.s, true);
    } else if (on('#search')) openSearch('');
    else if (on('#toggle-side')) showSide(!sideShown());
    else if (on('#shade')) doc.classList.remove('peek');
    else if (on('#toggle-graph')) toggleGraph();
    else if (on('#toggle-theme')) toggleTheme();
    else if (on('[data-folder]')) reveal(on('[data-folder]').dataset.folder);
    else if (on('.copy')) copy(on('.copy'));
    else if (on('.hide')) spoiler(on('.m').dataset.s, false);
    else if (on('.max')) maximize(on('.m').querySelector('img'));
  });
  document.addEventListener('dblclick', (e) => {
    if (e.target.matches('.m:not(.sp) img, .m.open img')) maximize(e.target);
  });
  document.addEventListener('keydown', (e) => {
    const mod = (e.metaKey || e.ctrlKey) && !e.altKey;
    if (mod && !e.shiftKey && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      if (dialog?.open) dialog.close();
      else if (!$('light')) openSearch('');
    } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'g' && !dialog?.open && !$('light')) {
      e.preventDefault();
      toggleGraph();
    } else if (mod && !e.shiftKey && e.key.toLowerCase() === 'f' && doc.classList.contains('graph') &&
      !dialog?.open && !$('light')) {
      // The browser finds text in notes itself, but can't in the graph.
      e.preventDefault();
      graph.openFind();
    } else if (mod && e.key === '\\') {
      e.preventDefault();
      showSide(!sideShown());
    } else if (e.key === 'Escape' && !dialog?.open && doc.classList.contains('graph') && graph.closeFind()) {
      e.preventDefault();
    } else if (e.key === 'Escape') {
      doc.classList.remove('peek');
    } else if ((e.key === 'Enter' || e.key === ' ') && e.target.matches?.('.sp:not(.open)')) {
      e.preventDefault();
      spoiler(e.target.dataset.s, true);
    }
  });
  const follow = () => { showGraph(); jump(); };
  addEventListener('hashchange', follow);
  addEventListener('DOMContentLoaded', follow);
})();
