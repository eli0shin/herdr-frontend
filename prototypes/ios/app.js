// PROTOTYPE, throwaway (ticket 073). See the comment at the top of index.html.
'use strict';

const P = new URLSearchParams(location.search);
const DEVICES = {
  'iphone-p': { w: 402, h: 874, kind: 'iphone', orient: 'p', name: 'iPhone portrait' },
  'iphone-l': { w: 874, h: 402, kind: 'iphone', orient: 'l', name: 'iPhone landscape' },
  // Eli's iPad is an iPad mini (A17 Pro): 744×1133 pt. It's the iPad the layouts are designed for.
  'ipad-l': { w: 1133, h: 744, kind: 'ipad', orient: 'l', name: 'iPad mini landscape' },
  'ipad-p': { w: 744, h: 1133, kind: 'ipad', orient: 'p', name: 'iPad mini portrait' },
  // Secondary: an 11-inch iPad, to check the layouts scale up.
  'ipad11-l': { w: 1210, h: 834, kind: 'ipad', orient: 'l', name: 'iPad 11" landscape' },
  'ipad11-p': { w: 834, h: 1210, kind: 'ipad', orient: 'p', name: 'iPad 11" portrait' },
};
const VARIANTS = { A: 'Desktop shell', B: 'Inbox', C: 'Terminal first' };
const SOFT_KB = { 'iphone-p': 216, 'iphone-l': 160, 'ipad-l': 300, 'ipad-p': 250, 'ipad11-l': 330, 'ipad11-p': 262 };
const PROG = {
  pi: { g: 'π', c: '#a78bfa', name: 'Pi' },
  claude: { g: '✳', c: '#d97757', name: 'Claude' },
  codex: { g: '◎', c: '#D4D4D4', name: 'Codex' },
  nvim: { g: 'N', c: '#57a143', name: 'Neovim' },
  fish: { g: '❯', c: '#8F8F8F', name: 'fish' },
};
const STATUS_C = { blocked: '#CCA700', done: '#89D185', working: '#3794FF', idle: '#8F8F8F' };
const RANK = { blocked: 0, done: 1, working: 2, idle: 3 };
const SECTION = { blocked: 'Needs you', done: 'Done', working: 'Working', idle: 'Idle' };
const LABELS = '1234567890asdfghjklqwertyuiopzxcvbnm';

// A phone or iPad shows the prototype itself, full screen; a desktop browser shows a device frame.
const REAL = matchMedia('(pointer: coarse)').matches && P.get('fill') !== '1';
const FILL = REAL || P.get('fill') === '1';
if (REAL) document.body.classList.add('realdev');
if (P.get('fill') === '1') document.body.classList.add('shot');

// ---------------------------------------------------------------- data

let SPACES, TABS, TERMS, AGENTS, MACHINES, nextId;

function seed() {
  nextId = 10;
  MACHINES = [
    { id: '', name: 'This computer', state: 'connected', how: 'ssh mac.tailnet', ver: 'hc 0.1.22' },
    { id: 'devbox', name: 'devbox', state: 'connected', how: 'relayed by This computer', ver: 'hc 0.1.22' },
    { id: 'omarchy', name: 'omarchy', state: 'unreachable', how: 'relayed by This computer', why: 'no route to host' },
  ];
  SPACES = [
    { id: 'hf', name: 'herdr-frontend', color: '#5b8def', machine: '', folder: '~/code/herdr-frontend', branch: 'main' },
    { id: 'ffs', name: 'ffs-mono-repo', color: '#e3814f', machine: '', folder: '~/code/ffs-mono-repo', branch: 'fix-checkout' },
    { id: 'dot', name: 'dotfiles', color: '#3fae6a', machine: '', folder: '~/.dotfiles', branch: 'main' },
    { id: 'api', name: 'api', color: '#8b7cf6', machine: 'devbox', folder: '~/src/api', branch: 'migrate' },
  ];
  TABS = [
    { id: 'hf1', space: 'hf', name: 'nvim', panes: ['t1', 't2'], dir: 'h' },
    { id: 'hf2', space: 'hf', name: 'fish', panes: ['t3'] },
    { id: 'hfA', space: 'hf', agent: 'a1', panes: ['a1'] },
    { id: 'hfB', space: 'hf', agent: 'a3', panes: ['a3'] },
    { id: 'ffs1', space: 'ffs', name: 'fish', panes: ['t4'] },
    { id: 'ffsA', space: 'ffs', agent: 'a2', panes: ['a2'] },
    { id: 'ffsB', space: 'ffs', agent: 'a6', panes: ['a6'] },
    { id: 'dot1', space: 'dot', name: 'fish', panes: ['t5'] },
    { id: 'dotA', space: 'dot', agent: 'a5', panes: ['a5'] },
    { id: 'api1', space: 'api', name: 'fish', panes: ['t6'] },
    { id: 'apiA', space: 'api', agent: 'a4', panes: ['a4'] },
  ];
  AGENTS = [
    { id: 'a1', prog: 'claude', title: 'ios research doc', space: 'hf', tab: 'hfA', status: 'blocked', since: '2m' },
    { id: 'a2', prog: 'pi', title: 'fix flaky checkout test', space: 'ffs', tab: 'ffsA', status: 'done', since: '6m', unseen: true, pr: '#1901' },
    { id: 'a3', prog: 'pi', title: 'orchestrator', space: 'hf', tab: 'hfB', status: 'working', since: '14m', workers: 2, ticket: '073' },
    { id: 'a4', prog: 'codex', title: 'api migration', space: 'api', tab: 'apiA', status: 'working', since: '3m', machine: 'devbox' },
    { id: 'a5', prog: 'pi', title: 'fish prompt tweaks', space: 'dot', tab: 'dotA', status: 'idle', since: '3h' },
    { id: 'a6', prog: 'claude', title: 'review PR 92', space: 'ffs', tab: 'ffsB', status: 'idle', since: '1d' },
  ];
  TERMS = {};
  const nvim = [];
  const code = [
    '{c-blue|use} crate::world::World;', '', '{c-dim|/// The peek: a live terminal in a dialog.}',
    '{c-blue|pub struct} {c-cyan|Peek} {', '    {c-blue|pub} address: {c-cyan|String},', '    {c-blue|pub} from: {c-cyan|Option}<{c-cyan|String}>,', '}', '',
    '{c-blue|impl} {c-cyan|Peek} {', '    {c-blue|pub fn} {c-yellow|open}(world: &{c-cyan|World}, at: &{c-blue|str}) -> {c-cyan|Option}<{c-blue|Self}> {',
    '        {c-blue|let} t = world.terminal(at)?;', '        {c-cyan|Some}({c-cyan|Peek} {', '            address: t.address.clone(),', '            from: t.parent.clone(),', '        })', '    }', '}',
  ];
  for (let i = 0; i < 34; i++) nvim.push(`{c-dim|${String(i + 1).padStart(3)}} ` + (code[i] ?? '{c-dim|~}'));
  nvim.push('{nvim-status| NORMAL  model/src/peek.rs  rust  12:9 }');
  TERMS.t1 = { id: 't1', kind: 'nvim', name: 'nvim', lines: nvim };
  TERMS.t2 = shell('t2', '~/code/herdr-frontend', ['{c-dim|# cargo watch is idle}']);
  const hist = ['{c-cyan|~/c/herdr-frontend} {c-mag|main} {c-green|❯} just test'];
  const tests = ['model::peek::opens_on_the_row', 'model::tabs::numbers_skip_hidden_tabs', 'model::agents::rank_follows_workers',
    'app::view::sidebar::rows_keep_their_border', 'terminal::vt::size_report_follows_resize', 'herdr_client::multi_viewer::last_active_wins',
    'copy_mode::motions::word_across_soft_wraps', 'app::shell::split_keeps_its_machine'];
  hist.push('cargo fmt --all --check', 'cargo clippy --workspace --all-targets -- -D warnings', '    {c-green|Finished} `dev` profile in 4.12s', 'cargo test --workspace');
  for (let r = 0; r < 14; r++) {
    hist.push('', `     {c-green|Running} unittests src/lib.rs (target/debug/deps/${['model', 'app', 'terminal', 'herdr_client'][r % 4]}-${(r * 7919).toString(16)})`, `running ${8} tests`);
    for (const t of tests) hist.push(`test ${t}_${r} ... {c-green|ok}`);
    hist.push(`test result: {c-green|ok}. 8 passed; 0 failed; 0 ignored`);
  }
  hist.push('', '{c-cyan|~/c/herdr-frontend} {c-mag|main} {c-green|❯} gh pr view 92 --web', 'Opening {c-link|https://github.com/eli0shin/herdr-frontend/pull/92} in your browser.');
  TERMS.t3 = shell('t3', '~/code/herdr-frontend', hist);
  TERMS.t4 = shell('t4', '~/code/ffs-mono-repo', []);
  TERMS.t5 = shell('t5', '~/.dotfiles', []);
  TERMS.t6 = shell('t6', '~/src/api', [], 'can@devbox ');
  TERMS.a1 = agentTerm('a1', [
    '{c-cl|✳} {c-b|Claude Code}  {c-dim|~/code/herdr-frontend}', '',
    '{c-dim|>} write docs/research/ios.md from the ticket', '',
    '{c-green|●} Read docs/research/herdr-core-protocol.md', '{c-green|●} Read docs/interop.md', '{c-green|●} Read crates/herdr-client/src/transport.rs',
    '{c-green|●} Ran {c-b|cargo check --target aarch64-apple-ios}', '  {c-dim|⎿ every crate builds for iOS once}', '  {c-dim|  ghostty-vt-sys links the iOS slice}', '',
    '{c-green|●} The plan: four research sections, the', '  feature matrix and a prototype under', '  prototypes/ios.', '',
    ...box(['[c-b/Create file]', 'docs/research/ios.md [c-green/+412]', '[c-dim/# iOS and iPadOS: research and UI]']),
  ], { q: 'Do you want to create {c-b|ios.md}?', opts: ['Yes', 'Yes, allow all edits this session', 'No, and tell Claude what to do (esc)'], cur: 0, then: ['{c-green|●} Wrote 412 lines to docs/research/ios.md'], done: ['{c-green|●} Done. The doc, the matrix and the', '  prototype are ready for review.'] });
  TERMS.a2 = agentTerm('a2', [
    '{c-pi|π} {c-b|fix flaky checkout test}  {c-dim|~/code/ffs-mono-repo}', '',
    '{c-dim|>} the checkout test fails one run in ten', '',
    'The test waited on a fixed 200 ms timer while', 'the cart service warmed up. It now waits for', 'the service to report ready.', '',
    '{c-green|✓} ran the suite 50 times: 0 failures', '{c-green|✓} pushed {c-b|fix-checkout} · PR {c-link|#1901} is green', '', '{c-dim|done in 6m 12s}',
  ]);
  TERMS.a3 = agentTerm('a3', [
    '{c-pi|π} {c-b|orchestrator · ticket 073}', '',
    'Workers', '  {c-blue|⠋} 073-ios-research   {c-dim|writing the doc}', '  {c-blue|⠋} 074-linux-build    {c-dim|cargo build}', '',
    '{c-dim|Waiting on workers. I report back when a}', '{c-dim|PR is ready for review.}',
  ]);
  TERMS.a4 = agentTerm('a4', [
    '{c-b|◎ codex}  {c-dim|can@devbox ~/src/api}', '', '{c-dim|>} migrate the orders table to the new schema', '',
    '• Read migrations/0042_orders.sql', '• Wrote migrations/0043_orders_v2.sql', '• Running the migration against the dev db…',
  ], null, { q: 'Allow command? {c-b|psql -f migrations/0043_orders_v2.sql}', opts: ['Yes', 'Yes, always for psql', 'No (esc)'], cur: 0, then: ['• Applied 0043_orders_v2 in 1.8s'], done: ['• Migration done. 2 tables changed.'] });
  TERMS.a5 = agentTerm('a5', ['{c-pi|π} {c-b|fish prompt tweaks}  {c-dim|~/.dotfiles}', '', 'Shortened the prompt to the last two path', 'segments and the branch.', '', '{c-dim|done in 2m 40s}']);
  TERMS.a6 = agentTerm('a6', ['{c-cl|✳} {c-b|Claude Code}  {c-dim|~/code/ffs-mono-repo}', '', '{c-dim|>} review PR 92', '', '{c-green|●} Two comments left on the PR.', '  Nothing blocking.']);
}

// A TUI's box, drawn with a CSS border in ch units: the browser's fallback box-drawing glyphs
// don't share the font's advance (the app draws them as cell sprites, as Ghostty does).
function box(rows) { return ['{tbox|' + rows.join('¦') + '}']; }
function shell(id, cwd, lines, user = '') {
  return { id, kind: 'shell', name: 'fish', cwd, user, lines: lines.slice(), input: '', last: '' };
}
function agentTerm(id, lines, ask = null, later = null) {
  return { id, kind: 'agent', name: id, lines: lines.slice(), input: '', ask, later };
}

// ---------------------------------------------------------------- state

const S = {};
function defaults() {
  const fromUrl = (k, ok, dflt) => (ok.includes(P.get(k)) ? P.get(k) : dflt);
  Object.assign(S, {
    v: S.v || fromUrl('v', Object.keys(VARIANTS), 'A'),
    d: S.d || fromUrl('d', Object.keys(DEVICES), 'iphone-p'),
    kb: S.kb || fromUrl('kb', ['soft', 'hw'], 'soft'),
    space: 'hf', tab: 'hf2', pane: 't3', tabPane: {},
    drawer: false, sidebar: null, kbOpen: false, ctrl: false, prefix: false, shift: false, digits: false,
    overlay: null, query: '', bNav: 'list', bTab: 'agents',
    sel: null, callout: null, banner: null, toast: null, scrollUp: 0,
    prevAgent: null, held: null,
  });
  if (S.v === 'C') { S.space = 'hf'; S.tab = 'hfB'; S.pane = 'a3'; }
  if (S.v === 'B' && dev().kind === 'ipad') { S.tab = 'hf1'; S.pane = 't1'; }
  if (S.v === 'A' && dev().kind === 'ipad') { S.tab = 'hf1'; S.pane = 't1'; }
}

function dev() {
  if (REAL) {
    const w = innerWidth, h = innerHeight;
    const phone = Math.min(w, h) < 600;
    return { ...DEVICES[(phone ? 'iphone-' : 'ipad-') + (w > h ? 'l' : 'p')], id: (phone ? 'iphone-' : 'ipad-') + (w > h ? 'l' : 'p'), w, h };
  }
  return { ...DEVICES[S.d], id: S.d };
}
const tabOf = (id) => TABS.find((t) => t.id === id);
const spaceOf = (id) => SPACES.find((s) => s.id === id);
const agentOf = (id) => AGENTS.find((a) => a.id === id);
const agentByTerm = (tid) => AGENTS.find((a) => a.id === tid);
const shownTabs = (space) => TABS.filter((t) => t.space === space && !t.agent);
const sidebarShown = () => (S.sidebar ?? dev().orient === 'l');

function ordered() {
  return AGENTS.slice().sort((a, b) => RANK[a.status] - RANK[b.status] || AGENTS.indexOf(a) - AGENTS.indexOf(b));
}
const needsCount = () => AGENTS.filter((a) => a.status === 'blocked').length;
const mostUrgent = () => ordered().find((a) => a.status === 'blocked') || ordered().find((a) => a.status === 'done' && a.unseen);

// ---------------------------------------------------------------- actions

function openAgent(id) {
  const a = agentOf(id);
  leaveAgent(id);
  S.space = a.space; S.tab = a.tab; S.pane = a.id;
  if (a.status === 'done') { a.unseen = false; S.held = a.id; }
  S.drawer = false; S.overlay = null; S.bNav = 'term'; S.sel = null; S.callout = null;
  if (S.banner === id) S.banner = null;
  if (dev().kind === 'ipad' && dev().orient === 'p' && S.v !== 'C') S.sidebar = false;
}
function leaveAgent(next) {
  // A viewed done agent stays in Done until you leave it (docs/sidebar.md "hold").
  if (S.held && S.held !== next) { const h = agentOf(S.held); if (h && h.status === 'done' && !h.unseen) h.status = 'idle'; S.held = null; }
}
function openTab(id) {
  const t = tabOf(id);
  if (t.agent) return openAgent(t.agent);
  leaveAgent(null);
  S.space = t.space; S.tab = id; S.pane = S.tabPane[id] || t.panes[0];
  S.drawer = false; S.overlay = null; S.bNav = 'term'; S.sel = null; S.callout = null;
}
function openSpace(id) {
  const t = shownTabs(id)[0];
  if (t) openTab(t.id);
}
function newTab(split) {
  const sp = spaceOf(S.space);
  const id = 't' + nextId++;
  TERMS[id] = shell(id, sp.folder, [], sp.machine ? 'can@' + sp.machine + ' ' : '');
  const cur = tabOf(S.tab);
  if (split && cur && !cur.agent) {
    cur.panes.push(id); cur.dir = cur.dir || 'h';
    S.pane = id; S.tabPane[cur.id] = id;
  } else {
    const n = shownTabs(S.space).length + 1;
    const t = { id: 'x' + nextId++, space: S.space, name: 'fish ' + n, panes: [id] };
    TABS.splice(TABS.indexOf(TABS.filter((x) => x.space === S.space).pop()) + 1, 0, t);
    openTab(t.id);
  }
  openKeyboard();
}
function nextAgent(dir) {
  const list = ordered();
  const i = list.findIndex((a) => a.id === S.pane);
  const n = i < 0 ? (dir > 0 ? 0 : list.length - 1) : (i + dir + list.length) % list.length;
  openAgent(list[n].id);
}
function openKeyboard() {
  S.kbOpen = true;
  if (REAL) { const k = document.getElementById('realkbd'); k.value = ' '; k.focus({ preventScroll: true }); }
}
function closeKeyboard() {
  S.kbOpen = false; S.ctrl = false; S.prefix = false;
  if (REAL) document.getElementById('realkbd').blur();
}
function showToast(text) {
  S.toast = text;
  clearTimeout(showToast.t);
  showToast.t = setTimeout(() => { S.toast = null; render(); }, 2200);
}
function attention(id) {
  const a = agentOf(id);
  const t = TERMS[id];
  if (t.later) { t.ask = t.later; t.later = null; }
  a.status = 'blocked'; a.since = 'now';
  if (S.pane !== id) {
    S.banner = id;
    clearTimeout(attention.t);
    attention.t = setTimeout(() => { S.banner = null; render(); }, 8000);
  }
}
function copySelection() {
  const t = TERMS[S.sel.tid];
  const [a, b] = [Math.min(S.sel.a, S.sel.b), Math.max(S.sel.a, S.sel.b)];
  const text = t.lines.slice(a, b + 1).map(plain).join('\n');
  const fallback = () => { const ta = document.createElement('textarea'); ta.value = text; document.body.appendChild(ta); ta.select(); try { document.execCommand('copy'); } catch (e) { /* prototype */ } ta.remove(); };
  if (navigator.clipboard && window.isSecureContext) navigator.clipboard.writeText(text).catch(fallback); else fallback();
  showToast(`Copied ${b - a + 1} line${b > a ? 's' : ''}`);
  S.sel = null; S.callout = null;
}

// ---------------------------------------------------------------- terminal input

function promptLine(t) {
  const short = t.cwd.replace('~/code/', '~/c/');
  return `${t.user ? '{c-green|' + t.user + '}' : ''}{c-cyan|${short}} {c-mag|${spaceOf(spaceOfTerm(t.id))?.branch || 'main'}} {c-green|❯} `;
}
function spaceOfTerm(tid) { const tab = TABS.find((x) => x.panes.includes(tid)); return tab ? tab.space : 'hf'; }

const RUN = {
  'just test': () => ['cargo fmt --all --check', 'cargo clippy --workspace --all-targets -- -D warnings', '    {c-green|Finished} `dev` profile in 3.98s', 'cargo test --workspace',
    '', 'running 412 tests', 'test model::peek::opens_on_the_row ... {c-green|ok}', 'test model::tabs::numbers_skip_hidden_tabs ... {c-green|ok}', 'test terminal::vt::size_report_follows_resize ... {c-green|ok}',
    '{c-dim|… 409 more}', 'test result: {c-green|ok}. 412 passed; 0 failed; 0 ignored'],
  ls: () => ['Cargo.toml  crates  docs  justfile  prototypes  scripts'],
  'git status': () => ['On branch main', 'nothing to commit, working tree clean'],
  'hc ls': () => ['{c-dim|ID     STATE    STATUS   PROGRAM  TITLE}', 't3     live     -        fish     herdr-frontend', 'a1     live     blocked  claude   ios research doc', 'a3     live     working  pi       orchestrator'],
  pwd: (t) => [t.cwd.replace('~', '/Users/eli')],
};

function termKey(tid, key) {
  const t = TERMS[tid];
  if (!t) return;
  if (S.ctrl && key.length === 1) { S.ctrl = false; key = 'C-' + key.toLowerCase(); }
  if (key === 'C-g') { S.prefix = true; return; }
  if (S.prefix) { S.prefix = false; return prefixKey(key); }
  if (t.kind === 'nvim') return;
  if (t.kind === 'shell') {
    if (key === 'Enter') {
      const cmd = t.input.trim();
      t.lines.push(promptLine(t) + t.input);
      t.input = '';
      if (cmd === 'clear') { t.lines = []; return; }
      if (cmd) { t.last = cmd; t.lines.push(...(RUN[cmd] ? RUN[cmd](t) : [`fish: Unknown command: {c-red|${cmd.split(' ')[0]}}`])); }
    } else if (key === 'Backspace') t.input = t.input.slice(0, -1);
    else if (key === 'C-c') { t.lines.push(promptLine(t) + t.input + '{c-dim|^C}'); t.input = ''; }
    else if (key === 'C-u') t.input = '';
    else if (key === 'ArrowUp') t.input = t.last;
    else if (key === 'C-l') t.lines = [];
    else if (key.length === 1) t.input += key;
    return;
  }
  // an agent
  const a = agentByTerm(tid);
  if (t.ask) {
    if (key === 'ArrowUp') t.ask.cur = (t.ask.cur + t.ask.opts.length - 1) % t.ask.opts.length;
    else if (key === 'ArrowDown' || key === 'Tab') t.ask.cur = (t.ask.cur + 1) % t.ask.opts.length;
    else if (/^[1-9]$/.test(key) && +key <= t.ask.opts.length) choose(t, a, +key - 1);
    else if (key === 'Enter') choose(t, a, t.ask.cur);
    else if (key === 'Escape') choose(t, a, t.ask.opts.length - 1);
    return;
  }
  if (key === 'Enter' && t.input.trim()) {
    t.lines.push('', '{c-dim|>} ' + t.input);
    t.input = '';
    work(a, t, ['', (a.prog === 'claude' ? '{c-green|●} ' : '') + 'On it.'], ['Done: that change is in, and the tests pass.']);
  } else if (key === 'Backspace') t.input = t.input.slice(0, -1);
  else if (key === 'C-c' || key === 'C-u') t.input = '';
  else if (key === 'Escape' && a.status === 'working') { a.status = 'idle'; t.lines.push('{c-red|Interrupted} · what should I do instead?'); clearTimeout(t.timer); }
  else if (key.length === 1) t.input += key;
}
function choose(t, a, i) {
  const ask = t.ask;
  t.ask = null;
  t.lines.push('', `{c-dim|${plain(ask.q)}} ${ask.opts[i]}`);
  if (i === ask.opts.length - 1) { a.status = 'idle'; t.lines.push('{c-dim|Stopped. Tell me what to do differently.}'); return; }
  work(a, t, ask.then, ask.done);
}
function work(a, t, now, later) {
  a.status = 'working'; a.since = 'now';
  t.lines.push(...now);
  clearTimeout(t.timer);
  t.timer = setTimeout(() => {
    t.lines.push(...later);
    a.status = 'done'; a.since = 'now';
    if (S.pane === a.id) { a.unseen = false; S.held = a.id; } else a.unseen = true;
    render();
  }, 2500);
}
function prefixKey(key) {
  switch (key) {
    case 't': return newTab(false);
    case 'v': return newTab(true);
    case 's': return act('spaces');
    case 'g': return act('palette');
    case 'b': return act('browse');
    case 'j': return nextAgent(1);
    case 'k': return nextAgent(-1);
    case '[': { const t = TERMS[S.pane]; if (t) { const n = t.lines.length; S.sel = { tid: t.id, a: Math.max(0, n - 1), b: Math.max(0, n - 1) }; showToast('COPY · tap lines to extend'); } return; }
    default: return;
  }
}

// ---------------------------------------------------------------- markup helpers

function esc(s) { return String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c])); }
function plain(line) { return line.replace(/\{[\w-]+\|([^}]*)\}/g, '$1'); }
function fmt(line) {
  let out = '', i = 0;
  const re = /\{([\w-]+)\|([^}]*)\}/g;
  let m;
  while ((m = re.exec(line))) {
    out += esc(line.slice(i, m.index));
    if (m[1] === 'tbox') { out += `<div class="tbox">${m[2].split('¦').map((r) => `<div>${fmt(r.replace(/\[(\w[\w-]*)\/([^\]]*)\]/g, '{$1|$2}'))}</div>`).join('')}</div>`; i = re.lastIndex; continue; }
    out += m[1] === 'c-link' ? `<span class="c-link" data-act="link" data-arg="${esc(m[2])}">${esc(m[2])}</span>` : `<span class="${m[1]}">${esc(m[2])}</span>`;
    i = re.lastIndex;
  }
  return out + esc(line.slice(i));
}
// Lines hold raw text with {cls|text} markup; fmt escapes it as it draws.

function mark(a, compact) {
  if (a.status === 'blocked') return compact ? '<span class="pill-needs">!</span>' : '<span class="pill-needs">Needs you</span>';
  if (a.status === 'done') return `<span class="dot" style="background:${STATUS_C.done}"></span>`;
  if (a.status === 'working') return '<span class="spin"></span>';
  return '<span class="ring"></span>';
}
function progIcon(p, size = 14) { const g = PROG[p]; return `<span class="icon" style="color:${g.c};font-size:${size}px">${g.g}</span>`; }
function termIcon(tid) { const a = agentByTerm(tid); return progIcon(a ? a.prog : TERMS[tid]?.kind === 'nvim' ? 'nvim' : 'fish'); }
function termTitle(tid) { const a = agentByTerm(tid); if (a) return a.title; const t = TERMS[tid]; return t ? t.name : ''; }
function tabTitle(tab, i) { return tab.name || String(i + 1); }
function lift(hex) { // the space color lifted 28% toward #e8e8e8, as the Agents list draws it
  const n = parseInt(hex.slice(1), 16), c = [n >> 16, (n >> 8) & 255, n & 255].map((v) => Math.round(v + (232 - v) * 0.28));
  return `rgb(${c.join(',')})`;
}

function agentRow(a, i, opts = {}) {
  const sp = spaceOf(a.space);
  const live = a.status !== 'idle';
  const focus = S.pane === a.id;
  const l2 = [];
  if (opts.space !== false) l2.push(`<span style="color:${lift(sp.color)}">${esc(sp.name)}</span>`);
  if (a.ticket) l2.push(`<span>${a.ticket}</span>`);
  if (a.workers) l2.push(`<span class="chip">${a.workers} workers</span>`);
  if (a.pr) l2.push(`<span class="chip">${a.pr}</span>`);
  if (a.machine) l2.push(`<span>${esc(a.machine)}</span>`);
  l2.push(`<span style="margin-left:auto;color:${live ? STATUS_C[a.status] : ''}">${a.since}</span>`);
  return `<button class="arow ${live ? 'live' : ''} ${focus ? 'focus' : ''} ${opts.big ? 'big' : ''}" style="--c:${STATUS_C[a.status]}" data-act="agent" data-arg="${a.id}">
    <div class="l1">${progIcon(a.prog)}<span class="t">${esc(a.title)}</span>${a.unseen ? '<span class="unseen"></span>' : ''}${mark(a, opts.compact)}<span class="jl">${opts.labels === false ? '' : LABELS[i] || ''}</span></div>
    <div class="l2">${l2.join('')}</div></button>`;
}
function agentList(opts = {}) {
  const list = ordered().filter((a) => !S.query || (a.title + ' ' + spaceOf(a.space).name).toLowerCase().includes(S.query.toLowerCase()));
  let html = '', last = null;
  list.forEach((a, i) => {
    if (a.status !== last) {
      const n = list.filter((x) => x.status === a.status).length;
      html += `<div class="sect">${SECTION[a.status]} <span>${n}</span></div>`;
      last = a.status;
    }
    html += agentRow(a, i, { ...opts, compact: !opts.big });
  });
  return `<div class="alist grow" style="padding:0 6px 8px">${html || '<div class="sect">No agent matches</div>'}</div>`;
}
function sideHeader(extra = '') {
  return `<div class="row" style="height:38px;flex:none;padding:0 8px 0 14px;gap:4px"><span class="dim grow">Agents</span>
    <button class="btn" title="Machine filter">🖥</button><button class="btn" title="Sort">🕘</button>${extra}</div>`;
}

function termView(tid, opts = {}) {
  const t = TERMS[tid];
  if (!t) return '';
  const focused = S.pane === tid;
  const cur = focused && S.kbOpen ? '<span class="cursor" style="background:var(--fg)"></span>' : '<span class="cursor"></span>';
  let rows = t.lines.map((l, i) => {
    const sel = S.sel && S.sel.tid === tid && i >= Math.min(S.sel.a, S.sel.b) && i <= Math.max(S.sel.a, S.sel.b);
    return `<div class="tl ${sel ? 'sel' : ''}" data-tid="${tid}" data-i="${i}">${fmt(l)}</div>`;
  }).join('');
  if (t.kind === 'shell') rows += `<div class="tl">${fmt(promptLine(t))}${esc(t.input)}${cur}</div>`;
  if (t.kind === 'agent') {
    if (t.ask) {
      rows += `<div class="tl"></div><div class="tl">${fmt(t.ask.q)}</div>` + t.ask.opts.map((o, i) =>
        `<div class="tl" data-act="choose" data-arg="${i}">${i === t.ask.cur ? '<span class="c-blue">❯</span>' : ' '} <span class="${i === t.ask.cur ? 'c-blue' : ''}">${i + 1}. ${esc(o)}</span></div>`).join('');
    } else {
      const a = agentByTerm(tid);
      if (a.status === 'working') rows += `<div class="tl"></div><div class="tl"><span class="c-cl">✻</span> Working… <span class="c-dim">(esc to interrupt)</span></div>`;
      rows += `<div class="tl"></div><div class="tl"><div class="tbox"><div><span class="c-dim">&gt;</span> ${esc(t.input)}${cur}</div></div></div>`;
    }
  }
  return `<div class="pane ${focused ? 'focused' : ''}" data-act="focuspane" data-arg="${tid}">
    ${opts.head || ''}<div class="term" data-term="${tid}" style="--tfs:${fontSize()}px">${rows}</div>
    <button class="latest" data-act="latest" data-arg="${tid}" style="display:none">↓ Latest</button></div>`;
}
// The mini's points are about as small as an iPhone's (163 pt per inch, the iPhone about 153), so it
// gets about the same size; an 11-inch iPad's points are bigger (132 per inch).
function fontSize() { const d = dev(); return d.kind !== 'ipad' ? 12.5 : Math.min(d.w, d.h) > 800 ? 14 : 13; }

function paneArea(splits) {
  const tab = tabOf(S.tab);
  if (!tab) return '<div class="grow"></div>';
  if (!tab.panes.includes(S.pane)) S.pane = tab.panes[0];
  if (splits && tab.panes.length > 1) {
    return `<div class="panes grow ${tab.dir === 'v' ? 'v' : ''}">${tab.panes.map((p) => termView(p)).join('')}</div>`;
  }
  let head = '';
  if (tab.panes.length > 1) {
    const i = tab.panes.indexOf(S.pane);
    head = `<button class="row" data-act="panemap" style="height:26px;flex:none;gap:8px;padding:0 10px;font-size:12px;color:var(--muted);border-bottom:1px solid var(--line)">
      <span class="panedots">${tab.panes.map((p, j) => `<i class="${j === i ? 'on' : ''}"></i>`).join('')}</span>
      <span>pane ${i + 1} of ${tab.panes.length} · ${esc(termTitle(S.pane))}</span><span style="margin-left:auto">⊞ panes</span></button>`;
  }
  return `<div class="col grow">${termView(S.pane, { head })}</div>`;
}

function tabPills(compact) {
  const tabs = shownTabs(S.space);
  return tabs.map((t, i) => `<button class="tab ${compact ? 'compact' : ''} ${S.tab === t.id ? 'on' : ''}" data-act="tab" data-arg="${t.id}">${termIcon(t.panes[0])}<span class="ellip">${esc(tabTitle(t, i))}</span>${t.panes.length > 1 ? '<span class="muted">⊞</span>' : ''}</button>`).join('');
}
function machineLabel() {
  const sp = spaceOf(S.space);
  return `<span class="dim row" style="gap:5px;flex:none;padding:0 6px">${sp.machine ? '▤ ' + esc(sp.machine) : '🖥 This computer'}</span>`;
}
function attnButton() {
  const n = needsCount();
  return n ? `<button class="btn" data-act="urgent" title="Go to the agent that needs you"><span class="badge">! ${n}</span></button>` : '';
}

// ---------------------------------------------------------------- keyboard UI

function kbArea(extra = '') {
  if (!S.kbOpen || S.kb !== 'soft') return '';
  const k = (label, key, cls = '') => `<button class="key ${cls}" data-act="key" data-arg="${esc(key)}">${label}</button>`;
  const bar = `<div class="accbar">${k('esc', 'Escape')}${`<button class="key ${S.ctrl ? 'on' : ''}" data-act="ctrl">ctrl</button>`}${k('tab', 'Tab')}
    <button class="key accent ${S.prefix ? 'on' : ''}" data-act="key" data-arg="C-g">⌃G</button>${k('←', 'ArrowLeft')}${k('↓', 'ArrowDown')}${k('↑', 'ArrowUp')}${k('→', 'ArrowRight')}
    ${k('|', '|')}${k('~', '~')}${k('/', '/')}${k('-', '-')}${extra}<button class="key" data-act="paste">paste</button><button class="key" data-act="hidekb">⌄</button></div>`;
  const prefix = S.prefix ? `<div class="prefixrow"><span class="muted">⌃G then</span> <span><b>t</b> new tab</span> <span><b>v</b> split</span> <span><b>s</b> spaces</span> <span><b>g</b> go to</span> <span><b>[</b> copy</span> <span><b>j</b>/<b>k</b> next/prev agent</span> <span><b>b</b> agents</span></div>` : '';
  if (REAL) return prefix + bar;
  const rows = S.digits ? ['1234567890', '-/:;()$&@"', '.,?!\''] : ['qwertyuiop', 'asdfghjkl', 'zxcvbnm'];
  const key = (c) => `<button class="k" data-act="key" data-arg="${esc(S.shift ? c.toUpperCase() : c)}">${esc(S.shift ? c.toUpperCase() : c)}</button>`;
  const soft = `<div class="softkb" style="height:${SOFT_KB[dev().id]}px">
    <div class="kr">${[...rows[0]].map(key).join('')}</div>
    <div class="kr">${[...rows[1]].map(key).join('')}</div>
    <div class="kr"><button class="k f" data-act="shift">${S.shift ? '⬆' : '⇧'}</button>${[...rows[2]].map(key).join('')}<button class="k f" data-act="key" data-arg="Backspace">⌫</button></div>
    <div class="kr"><button class="k f" data-act="digits">${S.digits ? 'ABC' : '123'}</button><button class="k sp" data-act="key" data-arg=" ">space</button><button class="k f" data-act="key" data-arg="Enter">return</button></div></div>`;
  return prefix + bar + soft;
}

// ---------------------------------------------------------------- overlays

function bannerView() {
  if (!S.banner) return '';
  const a = agentOf(S.banner), sp = spaceOf(a.space);
  const top = dev().kind === 'ipad' ? 'calc(var(--st) + 46px)' : 'calc(var(--st) + 6px)';
  return `<button class="banner" style="top:${top}" data-act="agent" data-arg="${a.id}">${progIcon(a.prog, 18)}
    <div class="grow"><div class="bt ellip">${esc(a.title)} needs you</div><div class="bb ellip">${esc(sp.name)}${sp.machine ? ' · ' + esc(sp.machine) : ''}</div></div><span class="pill-needs">Open</span></button>`;
}
function toastView() {
  if (!S.toast) return '';
  const bottom = S.kbOpen && S.kb === 'soft' ? (REAL ? 60 : SOFT_KB[dev().id] + 60) : 70;
  return `<div class="toast" style="bottom:calc(var(--sb) + ${bottom}px)">${esc(S.toast)}</div>`;
}
function paletteRows() {
  const q = S.query.toLowerCase();
  const m = (s) => !q || s.toLowerCase().includes(q);
  let rows = '';
  const ag = ordered().filter((a) => m(a.title + ' ' + spaceOf(a.space).name));
  if (ag.length) rows += '<div class="sect">Agents</div>' + ag.map((a) => `<button class="prow" data-act="agent" data-arg="${a.id}">${progIcon(a.prog)}<span class="grow ellip">${esc(a.title)}</span><span class="dim">${esc(spaceOf(a.space).name)}</span>${mark(a, true)}</button>`).join('');
  const tabs = TABS.filter((t) => !t.agent && m(spaceOf(t.space).name + ' ' + (t.name || '')));
  if (tabs.length) rows += '<div class="sect">Spaces and tabs</div>' + tabs.map((t) => { const sp = spaceOf(t.space); return `<button class="prow" data-act="tab" data-arg="${t.id}"><span class="sw" style="background:${sp.color}"></span><span class="grow ellip">${esc(sp.name)} <span class="muted">› ${esc(t.name)}</span></span><span class="dim">${t.panes.length > 1 ? t.panes.length + ' panes' : ''} ${sp.machine ? esc(sp.machine) : ''}</span></button>`; }).join('');
  const actions = [['New tab', 'newtab', '⌃G t'], ['Split right', 'split', '⌃G v'], ['New space…', 'newspace', '⌘N'], ['Copy mode', 'copymode', '⌃G ['], ['Machines', 'machines', ''], ['Keys', 'keys', '⌘/']].filter((x) => m(x[0]));
  if (actions.length) rows += '<div class="sect">Commands</div>' + actions.map(([n, a, k]) => `<button class="prow" data-act="${a}"><span class="icon muted">›</span><span class="grow">${n}</span><span class="dim">${k}</span></button>`).join('');
  return rows;
}
function paletteView() {
  const rows = paletteRows();
  const d = dev();
  const box = d.kind === 'ipad' ? 'left:50%;width:600px;margin-left:-300px;top:calc(var(--st) + 40px);max-height:70%' : 'left:0;right:0;top:var(--st);bottom:0;border-radius:0;border:0';
  return `<div class="scrim" data-act="close"></div><div class="popup" style="${box}">
    <div class="row" style="flex:none"><div class="search grow"><span>⌕</span><input id="q" placeholder="Go to…" value="${esc(S.query)}" autocomplete="off" autocapitalize="off" spellcheck="false"></div>${d.kind === 'iphone' ? '<button class="btn" data-act="close" style="margin-right:8px">Cancel</button>' : ''}</div>
    <div class="alist grow" style="padding-bottom:12px">${rows}</div></div>`;
}
function spacesView() {
  const d = dev();
  const box = d.kind === 'ipad' ? 'left:50%;width:520px;margin-left:-260px;top:calc(var(--st) + 40px);max-height:60%' : 'left:0;right:0;bottom:0;max-height:75%;border-radius:14px 14px 0 0;padding-bottom:var(--sb)';
  const rows = SPACES.map((sp, i) => {
    const ag = AGENTS.filter((a) => a.space === sp.id);
    const st = ag.some((a) => a.status === 'blocked') ? `<span style="color:${STATUS_C.blocked}">●</span>` : ag.some((a) => a.status === 'working') ? `<span style="color:${STATUS_C.working}">◐</span>` : '<span class="muted">○</span>';
    return `<button class="prow ${S.space === sp.id ? 'cur' : ''}" data-act="space" data-arg="${sp.id}"><span class="dim" style="width:12px">${i + 1}</span>${st}<span class="sw" style="background:${sp.color}"></span><span class="grow ellip" style="${S.space === sp.id ? 'font-weight:600' : ''}">${esc(sp.name)}</span><span class="dim">${sp.machine ? esc(sp.machine) + ' · ' : ''}${shownTabs(sp.id).length} tabs</span></button>`;
  }).join('');
  return `<div class="scrim" data-act="close"></div><div class="popup" style="${box}"><div class="row" style="padding:12px 14px 4px;flex:none"><b class="grow">Spaces</b><button class="btn" data-act="newspace">＋ New space</button></div>${rows}<div style="height:8px"></div></div>`;
}
function paneMapView() {
  const tab = tabOf(S.tab);
  const d = dev();
  const box = d.kind === 'ipad' ? 'left:50%;width:520px;margin-left:-260px;top:120px;height:340px' : 'left:12px;right:12px;top:calc(var(--st) + 60px);height:300px';
  return `<div class="scrim" data-act="close"></div><div class="popup" style="${box};padding:12px"><div class="row" style="margin-bottom:10px"><b class="grow">${esc(spaceOf(tab.space).name)} › ${esc(tab.name || '')}</b><button class="btn" data-act="split">＋ Split</button></div>
    <div class="grow" style="display:flex;gap:6px;${tab.dir === 'v' ? 'flex-direction:column' : ''}">${tab.panes.map((p, i) => `<button data-act="pickpane" data-arg="${p}" style="flex:1;border:1px solid ${p === S.pane ? 'var(--working)' : 'var(--line)'};border-radius:8px;background:${p === S.pane ? 'rgba(55,148,255,.1)' : '#181818'};display:flex;flex-direction:column;align-items:center;justify-content:center;gap:6px">${termIcon(p)}<span>${esc(termTitle(p))}</span><span class="dim">pane ${i + 1}</span></button>`).join('')}</div></div>`;
}
function machinesList() {
  return MACHINES.map((m) => `<div class="prow"><span class="dot" style="background:${m.state === 'connected' ? STATUS_C.done : '#f48771'}"></span><div class="grow"><div>${esc(m.name)}</div><div class="dim">${esc(m.how)} · ${m.state === 'connected' ? esc(m.ver) : esc(m.why)}</div></div>${m.state === 'connected' ? '' : '<button class="btn" style="border:1px solid var(--line)">Connect</button>'}</div>`).join('');
}
function machinesView() {
  const d = dev();
  const box = d.kind === 'ipad' ? 'left:50%;width:520px;margin-left:-260px;top:120px' : 'left:0;right:0;bottom:0;border-radius:14px 14px 0 0;padding-bottom:var(--sb)';
  return `<div class="scrim" data-act="close"></div><div class="popup" style="${box}"><div class="row" style="padding:12px 14px 4px"><b class="grow">Machines</b><button class="btn">＋ Add</button></div>${machinesList()}<div style="height:8px"></div></div>`;
}
function calloutView() {
  if (S.callout && S.callout.link) {
    return `<div class="callout" data-callout style="top:${S.callout.y}px;left:${S.callout.x}px"><button data-act="openlink">Open</button><button data-act="copylink">Copy link</button><button data-act="close">✕</button></div>`;
  }
  if (!S.sel) return '';
  return `<div class="callout" data-callout style="visibility:hidden"><button data-act="copy">Copy</button><button data-act="selall">Select all</button><button data-act="selup">↑ More</button><button data-act="unsel">✕</button></div>`;
}
function overlays() {
  let h = '';
  if (S.overlay === 'palette') h += paletteView();
  if (S.overlay === 'spaces') h += spacesView();
  if (S.overlay === 'panemap') h += paneMapView();
  if (S.overlay === 'machines') h += machinesView();
  if (S.overlay === 'keys') h += `<div class="scrim" data-act="close"></div><div class="popup" style="left:5%;right:5%;top:15%;padding:14px;font-size:13px;line-height:1.7"><b>Keys</b><br>⌃G t new tab · ⌃G v split · ⌃G s spaces · ⌃G g go to · ⌃G [ copy mode · ⌃G j/k next/prev agent · ⌃G b agents<br><span class="muted">Hardware keyboard: the desktop's keys.json, ⌘ shortcuts included.</span></div>`;
  return h + bannerView() + toastView() + calloutView();
}

// ---------------------------------------------------------------- variant A: desktop shell

function variantA() {
  const d = dev();
  if (d.kind === 'ipad') {
    const over = d.orient === 'p';
    const side = sidebarShown() ? `<div class="col" style="width:${over ? 340 : 300}px;flex:none;border-right:1px solid var(--line);background:var(--bg);${over ? 'position:absolute;top:0;bottom:0;left:0;z-index:31' : ''}">${sideHeader(over ? '<button class="btn" data-act="sidebar">✕</button>' : '')}${agentList()}</div>` : '';
    const sp = spaceOf(S.space);
    const bar = `<div class="tabbar"><button class="btn" data-act="sidebar" title="Agents (⌘B)">☰</button>
      <button class="spacechip" data-act="spaces"><span class="sw" style="background:${sp.color}"></span>${esc(sp.name)} ▾</button>${tabPills()}
      <button class="btn" data-act="newtab" title="New tab (⌘T)">＋</button><span class="grow"></span>${attnButton()}${machineLabel()}</div>`;
    return `<div class="row grow" style="align-items:stretch;position:relative">${over ? '' : side}<div class="col grow">${bar}${paneArea(true)}</div>${over && sidebarShown() ? '<div class="scrim" data-act="sidebar"></div>' + side : ''}</div>`;
  }
  const sp = spaceOf(S.space);
  const a = agentByTerm(S.pane);
  const title = a ? `${progIcon(a.prog)}<span class="ellip">${esc(a.title)}</span>${mark(a, true)}` : `<span class="sw" style="background:${sp.color}"></span><span class="ellip">${esc(sp.name)}</span><span class="muted">▾</span>`;
  const drawer = S.drawer ? `<div class="scrim" data-act="drawer"></div><div class="col" style="position:absolute;top:0;bottom:0;left:0;width:86%;z-index:31;background:var(--bg);border-right:1px solid var(--line);padding-top:var(--st);padding-bottom:var(--sb);padding-left:var(--sl)">
      ${sideHeader('<button class="btn" data-act="drawer">✕</button>')}${agentList({ big: true })}
      <div class="hr"></div><button class="prow" data-act="spaces"><span class="icon">▦</span><span class="grow">Spaces</span><span class="dim">${SPACES.length}</span></button>
      <button class="prow" data-act="machines"><span class="icon">🖥</span><span class="grow">Machines</span><span class="dim">1 offline</span></button></div>` : '';
  if (d.orient === 'l') {
    const hide = S.kbOpen && S.kb === 'soft';
    const bar = hide ? '' : `<div class="tabbar" style="height:34px"><button class="btn" data-act="drawer">☰</button><button class="spacechip" style="height:26px" data-act="spaces"><span class="sw" style="background:${sp.color}"></span>${esc(sp.name)}</button>${a ? `<span class="tab compact on">${progIcon(a.prog)}${esc(a.title)}</span>` : ''}${tabPills(true)}<button class="btn" data-act="newtab">＋</button><span class="grow"></span>${attnButton()}${machineLabel()}</div>`;
    return `<div class="col grow" style="position:relative">${bar}${paneArea(false)}</div>${drawerFull(drawer)}`;
  }
  const top = `<div class="row" style="height:44px;flex:none;padding:0 4px;gap:2px"><button class="btn big" data-act="drawer">☰</button>
    <button class="row grow" data-act="${a ? 'drawer' : 'spaces'}" style="gap:7px;justify-content:center;font-size:14px;min-width:0">${title}</button>${attnButton() || '<span style="width:44px"></span>'}</div>`;
  const strip = `<div class="tabbar" style="height:36px;border-bottom:1px solid var(--line)">${a ? `<button class="tab compact on">${progIcon(a.prog)}<span class="ellip">${esc(a.title)}</span></button>` : ''}${tabPills(true)}<button class="btn" data-act="newtab">＋</button></div>`;
  return `<div class="col grow" style="position:relative">${top}${S.kbOpen && S.kb === 'soft' ? '' : strip}${paneArea(false)}</div>${drawerFull(drawer)}`;
}
// The drawer covers the whole screen, status bar included, so it renders outside .safe.
function drawerFull(html) { S._drawer = html; return ''; }

// ---------------------------------------------------------------- variant B: inbox

function variantB() {
  const d = dev();
  const soft = S.kbOpen && S.kb === 'soft';
  const listCol = (width, over) => `<div class="col" style="width:${width}px;flex:none;border-right:1px solid var(--line);background:var(--bg);${over ? 'position:absolute;top:0;bottom:0;left:0;z-index:31' : ''}">
    <div class="segc">${['agents', 'spaces', 'machines'].filter((x) => d.kind === 'ipad' || x !== 'machines').map((x) => `<button class="${S.bTab === x ? 'on' : ''}" data-act="btab" data-arg="${x}">${x[0].toUpperCase() + x.slice(1)}${x === 'agents' && needsCount() ? ` <span class="badge" style="height:16px;min-width:16px;font-size:10px">${needsCount()}</span>` : ''}</button>`).join('')}</div>
    ${bList(false)}</div>`;
  if (d.kind === 'ipad') {
    const over = d.orient === 'p';
    const tab = tabOf(S.tab), sp = spaceOf(S.space), a = agentByTerm(S.pane);
    const head = `<div class="navbar" style="border-bottom:1px solid var(--line)">${over || !sidebarShown() ? '<button class="btn" data-act="sidebar">☰</button>' : ''}
      <span class="sw" style="background:${sp.color}"></span><span class="ellip" style="font-size:14px">${esc(sp.name)} <span class="muted">› ${a ? esc(a.title) : esc(tab.name || '')}</span></span>${a ? mark(a) : ''}
      <span class="grow"></span>${attnButton()}<button class="btn" data-act="split" title="Split right">◫</button><button class="btn" data-act="newtab" title="New tab">＋ Tab</button>${machineLabel()}</div>`;
    return `<div class="row grow" style="align-items:stretch;position:relative">${!over && sidebarShown() ? listCol(340) : ''}<div class="col grow">${head}${paneArea(true)}</div>${over && sidebarShown() ? '<div class="scrim" data-act="sidebar"></div>' + listCol(380, true) : ''}</div>`;
  }
  if (d.orient === 'l') {
    const a = agentByTerm(S.pane);
    const head = `<div class="row" style="height:30px;flex:none;gap:6px;padding:0 8px;border-bottom:1px solid var(--line);font-size:12.5px">${termIcon(S.pane)}<span class="ellip">${esc(termTitle(S.pane))}</span>${a ? mark(a, true) : ''}<span class="grow"></span><span class="dim">${esc(spaceOf(S.space).name)}</span></div>`;
    return `<div class="row grow" style="align-items:stretch">${soft ? '' : listCol(270)}<div class="col grow">${head}${paneArea(false)}</div></div>`;
  }
  if (S.bNav === 'term') {
    const a = agentByTerm(S.pane), tab = tabOf(S.tab), sp = spaceOf(S.space);
    const back = S.bTab === 'spaces' ? 'Spaces' : 'Agents';
    const head = `<div class="navbar" style="border-bottom:1px solid var(--line)"><button class="btn" data-act="back" style="color:var(--working);font-size:15px;position:relative">‹ ${back}${back === 'Agents' && needsCount() ? ` <span class="badge" style="height:16px;min-width:16px;font-size:10px">${needsCount()}</span>` : ''}</button>
      <div class="col grow" style="align-items:center;min-width:0"><div class="row" style="gap:6px;font-size:14px;max-width:100%">${termIcon(S.pane)}<span class="ellip">${esc(termTitle(S.pane))}</span>${a ? mark(a, true) : ''}</div><div class="dim ellip" style="max-width:100%"><span style="color:${lift(sp.color)}">${esc(sp.name)}</span>${sp.machine ? ' · ' + esc(sp.machine) : ''}${tab.name ? ' › ' + esc(tab.name) : ''}</div></div>
      ${tab.panes.length > 1 ? '<button class="btn" data-act="panemap">⊞</button>' : ''}<button class="btn" data-act="newtab">＋</button></div>`;
    return `<div class="col grow">${head}${paneArea(false)}</div>`;
  }
  const titles = { agents: 'Agents', spaces: 'Spaces', machines: 'Machines' };
  const bar = `<div class="tabbar-ios">${[['agents', '◉', 'Agents'], ['spaces', '▦', 'Spaces'], ['machines', '🖥', 'Machines']].map(([k, i, n]) => `<button class="${S.bTab === k ? 'on' : ''}" data-act="btab" data-arg="${k}"><span class="ti">${i}</span>${n}${k === 'agents' && needsCount() ? `<span class="badge">${needsCount()}</span>` : ''}</button>`).join('')}</div>`;
  S._tabbar = bar;
  return `<div class="col grow"><div class="row" style="flex:none"><div class="largetitle grow">${titles[S.bTab]}</div>${S.bTab === 'spaces' ? '<button class="btn" data-act="newspace" style="margin-right:10px">＋</button>' : ''}</div>${bList(true)}</div>`;
}
function bList(big) {
  if (S.bTab === 'machines') return `<div class="alist grow">${machinesList()}</div>`;
  if (S.bTab === 'spaces') {
    return `<div class="alist grow">${SPACES.map((sp) => {
      const tabs = TABS.filter((t) => t.space === sp.id);
      return `<div class="spacecard"><div class="row" style="gap:8px"><span class="sw" style="background:${sp.color}"></span><b class="grow ellip" style="font-weight:600">${esc(sp.name)}</b><span class="dim">${sp.machine ? esc(sp.machine) : 'This computer'}</span></div>
        <div class="tabmaps">${tabs.map((t, i) => { const a = t.agent && agentOf(t.agent); return `<button class="tabmap ${S.tab === t.id ? 'on' : ''}" data-act="tab" data-arg="${t.id}"><div class="m ${t.dir === 'v' ? 'v' : ''}">${t.panes.map((p) => `<i class="${p === S.pane ? 'on' : ''}"></i>`).join('')}</div><div class="n row" style="gap:4px">${a ? progIcon(a.prog, 11) : ''}<span class="ellip">${esc(a ? a.title : tabTitle(t, i))}</span>${a ? mark(a, true) : ''}</div></button>`; }).join('')}
        <button class="tabmap" data-act="newtabin" data-arg="${sp.id}"><div class="m" style="align-items:center;justify-content:center;color:var(--muted)">＋</div><div class="n">New tab</div></button></div></div>`;
    }).join('')}</div>`;
  }
  return `${big ? `<div class="search" style="margin-top:0"><span>⌕</span><input id="q" placeholder="Search agents and terminals" value="${esc(S.query)}" autocomplete="off" autocapitalize="off" spellcheck="false"></div>` : ''}${agentList({ big, labels: false })}`;
}

// ---------------------------------------------------------------- variant C: terminal first

function variantC() {
  const d = dev();
  const soft = S.kbOpen && S.kb === 'soft';
  const a = agentByTerm(S.pane), sp = spaceOf(S.space), tab = tabOf(S.tab);
  const pill = (small) => `<button class="titlepill" data-act="palette" style="${small ? 'height:28px;font-size:12px' : ''}">${termIcon(S.pane)}<span class="ellip">${esc(termTitle(S.pane))}</span>${a ? mark(a, true) : ''}<span class="dim ellip"><span style="color:${lift(sp.color)}">${esc(sp.name)}</span>${tab.name ? ' › ' + esc(tab.name) : ''}</span><span class="muted">⌄</span></button>`;
  const chips = ordered().map((x, i) => `<button class="dchip ${x.id === S.pane ? 'on' : ''} ${x.status === 'blocked' ? 'needs' : ''}" data-act="agent" data-arg="${x.id}">${progIcon(x.prog)}<span class="ellip">${esc(x.title)}</span>${mark(x, true)}<span class="jl">${LABELS[i]}</span></button>`).join('');
  const rail = (left) => `<div class="rail ${left ? 'left' : ''}">${ordered().map((x, i) => `<button class="rchip ${x.id === S.pane ? 'on' : ''} ${x.status === 'blocked' ? 'needs' : ''}" data-act="agent" data-arg="${x.id}" title="${esc(x.title)}"><span class="ic" style="color:${PROG[x.prog].c}">${PROG[x.prog].g}</span><span>${LABELS[i]}</span><span class="st">${mark(x, true)}</span></button>`).join('')}
    <button class="rchip" data-act="palette"><span class="ic">⌕</span><span>go to</span></button><button class="rchip" data-act="newtab"><span class="ic">＋</span><span>tab</span></button></div>`;
  if (d.kind === 'ipad') {
    const top = `<div class="row" style="height:44px;flex:none;gap:8px;padding:0 10px;border-bottom:1px solid var(--line)" data-swipe>${pill()}<span class="grow"></span>${tab.panes.length > 1 ? `<span class="dim">${tab.panes.length} panes</span>` : ''}${attnButton()}${machineLabel()}</div>`;
    return `<div class="row grow" style="align-items:stretch"><div class="col grow">${top}${paneArea(true)}</div>${rail(false)}</div>`;
  }
  if (d.orient === 'l') {
    return `<div class="row grow" style="align-items:stretch">${soft ? '' : rail(true)}<div class="col grow" style="position:relative"><div class="row" style="height:34px;flex:none;gap:6px;padding:0 6px" data-swipe>${pill(true)}<span class="grow"></span>${attnButton()}</div>${paneArea(false)}</div></div>`;
  }
  const top = `<div class="row" style="height:48px;flex:none;gap:4px;padding:0 6px" data-swipe><button class="btn" data-act="prev">‹</button><div class="grow row" style="justify-content:center;min-width:0">${pill()}</div><button class="btn" data-act="next">›</button></div>`;
  const dock = soft ? '' : `<div class="dock">${chips}<button class="dchip" data-act="newtab">＋ tab</button></div>`;
  return `<div class="col grow">${top}${paneArea(false)}${dock}</div>`;
}

// ---------------------------------------------------------------- render

const STAGE = document.getElementById('stage');
let lastScroll = {};

function render() {
  const d = dev();
  // keep each terminal's place: at the bottom stays at the bottom
  document.querySelectorAll('.term').forEach((el) => { lastScroll[el.dataset.term] = { top: el.scrollTop, bottom: el.scrollHeight - el.scrollTop - el.clientHeight < 4 }; });
  const qFocused = document.activeElement && document.activeElement.id === 'q';
  S._drawer = ''; S._tabbar = '';
  const body = S.v === 'A' ? variantA() : S.v === 'B' ? variantB() : variantC();
  const extraKey = S.v === 'C' ? '<button class="key" data-act="palette">go to</button>' : '';
  const kbup = S.kbOpen && S.kb === 'soft';
  const hw = S.kbOpen && S.kb === 'hw' ? '<div class="hwkb">hardware keyboard · ⌃G prefix · no key bar</div>' : '';
  const framed = !REAL;
  const screen = `<div class="dev ${d.kind} ${d.id} ${FILL ? 'fill' : ''} ${framed ? 'framed' : 'real'}" id="dev" style="width:${d.w}px;height:${REAL && window.visualViewport ? Math.round(visualViewport.height) + 'px' : d.h + 'px'}">
    ${framed && d.id !== 'iphone-l' ? `<div class="sysbar"><span>9:41</span><span>${d.kind === 'iphone' && d.orient === 'l' ? '' : '5G ▮▮▮▯'}</span></div>${d.kind === 'iphone' ? '<div class="island"></div>' : ''}` : ''}
    <div class="safe ${kbup ? 'kbup' : ''}">${body}${S._tabbar}${kbArea(extraKey)}</div>${S._drawer}${hw}${overlays()}
    ${framed && !kbup ? '<div class="homebar"></div>' : ''}</div>`;
  if (FILL) {
    STAGE.style.cssText = 'position:absolute;inset:0;display:block;padding:0';
    STAGE.innerHTML = screen;
    if (REAL && window.visualViewport) STAGE.firstElementChild.style.transform = `translateY(${visualViewport.offsetTop}px)`;
  } else {
    const panelW = 300, padW = d.kind === 'ipad' ? 32 : 24;
    const scale = Math.min(1, (innerWidth - panelW - 80 - padW) / d.w, (innerHeight - 96 - padW) / d.h);
    STAGE.innerHTML = `<div id="frame" class="${d.kind}" style="width:${d.w * scale + padW}px;height:${d.h * scale + padW}px"><div id="scaler" style="transform:scale(${scale});width:${d.w}px;height:${d.h}px">${screen}</div></div><div id="panel">${panel()}</div>`;
  }
  afterRender(qFocused);
  renderSwitcher();
  const u = new URL(location.href);
  u.searchParams.set('v', S.v); if (!REAL) u.searchParams.set('d', S.d); u.searchParams.set('kb', S.kb); u.searchParams.delete('s');
  history.replaceState(null, '', u);
}

function afterRender(qFocused) {
  document.querySelectorAll('.term').forEach((el) => {
    const id = el.dataset.term, was = lastScroll[id];
    if (!was || was.bottom) el.scrollTop = el.scrollHeight; else el.scrollTop = was.top;
    if (S.scrollUp && id === S.pane) { el.scrollTop = Math.max(0, el.scrollHeight - el.clientHeight - S.scrollUp); }
    el.onscroll = () => updateLatest(el);
    updateLatest(el);
  });
  S.scrollUp = 0;
  if (S.sel) {
    const first = document.querySelector(`.tl.sel[data-tid="${S.sel.tid}"]`);
    const c = document.querySelector('[data-callout]');
    const devEl = document.getElementById('dev');
    if (first && c && devEl) {
      const term = first.closest('.term');
      if (S.sel.reveal) { term.scrollTop = first.offsetTop - term.clientHeight / 3; S.sel.reveal = false; }
      const place = () => {
        const scale = devEl.getBoundingClientRect().width / devEl.offsetWidth;
        const r = first.getBoundingClientRect(), dr = devEl.getBoundingClientRect();
        const y = (r.top - dr.top) / scale - 46, x = Math.max(8, Math.min((r.left - dr.left) / scale + 10, devEl.offsetWidth - c.offsetWidth - 8));
        c.style.top = Math.max(8, y) + 'px'; c.style.left = x + 'px'; c.style.visibility = 'visible';
      };
      place();
      term.addEventListener('scroll', place);
    }
  }
  const q = document.getElementById('q');
  if (q) {
    // Typing re-renders only the list, so the field (and the on-screen keyboard) stays put.
    q.oninput = () => {
      S.query = q.value;
      if (S.overlay === 'palette') document.querySelector('.popup .alist').innerHTML = paletteRows();
      else q.closest('.search').nextElementSibling.outerHTML = agentList({ big: true, labels: false });
    };
    q.onkeydown = (e) => { if (e.key === 'Escape') { act('close'); } if (e.key === 'Enter') { const first = document.querySelector('.popup .prow[data-act], .alist .arow'); if (first) first.click(); } };
    if (qFocused || S.overlay === 'palette') { q.focus({ preventScroll: true }); q.setSelectionRange(q.value.length, q.value.length); }
  }
}
function updateLatest(el) {
  const btn = el.parentElement.querySelector('.latest');
  if (btn) btn.style.display = el.scrollHeight - el.scrollTop - el.clientHeight > 40 ? 'inline-flex' : 'none';
}

function gridOf(tid) {
  const el = document.querySelector(`.term[data-term="${tid}"]`);
  if (!el) return null;
  const fs = fontSize();
  const probe = document.createElement('span');
  probe.style.cssText = `font-family:var(--mono);font-size:${fs}px;position:absolute;visibility:hidden;white-space:pre`;
  probe.textContent = 'M'.repeat(20);
  el.appendChild(probe);
  const cw = probe.getBoundingClientRect().width / 20 / (el.getBoundingClientRect().width / el.offsetWidth || 1);
  probe.remove();
  return { cols: Math.floor((el.clientWidth - 8) / cw), rows: Math.floor(el.clientHeight / (fs * 1.25)) };
}

function stateText() {
  const d = dev(), a = agentByTerm(S.pane), tab = tabOf(S.tab), sp = spaceOf(S.space);
  const g = gridOf(S.pane);
  const lines = [
    `variant   ${S.v} · ${VARIANTS[S.v]}`, `device    ${d.name}${REAL ? ' (this screen)' : ''}`, `keyboard  ${S.kb === 'hw' ? 'hardware' : 'on-screen'}, ${S.kbOpen ? 'typing' : 'not typing'}`,
    `shown     ${sp.name}${sp.machine ? ' (' + sp.machine + ')' : ''} › ${a ? 'agent ' + a.title : tab.name}`, `pane      ${S.pane} (${tab.panes.length} in tab)`,
  ];
  if (g) lines.push(`grid      ${g.cols}×${g.rows} visible`, 'size      this screen holds the size while it shows the pane');
  if (S.overlay) lines.push(`popup     ${S.overlay}`);
  if (S.sel) lines.push(`select    ${S.sel.tid} rows ${Math.min(S.sel.a, S.sel.b)}–${Math.max(S.sel.a, S.sel.b)}`);
  lines.push('', 'agents', ...ordered().map((x) => `  ${x.status.padEnd(8)} ${x.title}${x.unseen ? ' •' : ''}`));
  return lines.join('\n');
}

const FLOWS = [
  ['Pick the agent that needs you', 'browse'],
  ['Read and answer it', 'open:a1,kb'],
  ['…answered: the agent works', 'open:a1,kb,key:1'],
  ['Start a new tab', 'tab:hf2,newtab'],
  ['Run a command', 'tab:hf2,newtab,type:just test,key:Enter'],
  ['Scroll back', 'tab:hf2,scrollup'],
  ['Copy text', 'tab:hf2,select:t3:118:122'],
  ['Another agent needs you meanwhile', 'tab:hf2,attn:a4'],
  ['Spaces', 'spaces'],
  ['Go to… (palette)', 'palette'],
  ['A split tab, one pane at a time', 'tab:hf1,panemap'],
  ['Prefix key ⌃G', 'tab:hf2,kb,prefix'],
];

function panel() {
  const seg = (k, vals) => `<div class="seg">${vals.map(([v, n]) => `<button class="${S[k] === v ? 'on' : ''}" data-act="set" data-arg="${k}=${v}">${n}</button>`).join('')}</div>`;
  return `<h2>Variant</h2>${seg('v', Object.entries(VARIANTS).map(([k, n]) => [k, k + ' · ' + n]))}
    <h2>Device</h2>${seg('d', Object.entries(DEVICES).map(([k, x]) => [k, x.name]))}
    <h2>Keyboard</h2>${seg('kb', [['soft', 'On-screen'], ['hw', 'Hardware']])}
    <h2>Key flows</h2><ol>${FLOWS.map(([n, s]) => `<li><button data-act="flow" data-arg="${esc(s)}">${esc(n)}</button></li>`).join('')}</ol>
    <p class="note">Click into a terminal to type (your keyboard works). Long-press a line to select. ⌃G is the prefix. ← → switch variants when you aren't typing.</p>
    <h2>State</h2><pre>${esc(stateText())}</pre><p><button data-act="reset" style="color:#9cdcfe">Reset</button></p>`;
}

function renderSwitcher() {
  const sw = document.getElementById('switcher');
  sw.innerHTML = `<button data-sw="-1">‹</button><span class="lbl"><span class="tag">PROTOTYPE</span>${S.v} · ${VARIANTS[S.v]}</span><button data-sw="1">›</button>${REAL ? '<button data-sw="menu">☰</button>' : ''}`;
}
function protoMenu() {
  let m = document.getElementById('protomenu');
  if (m) { m.remove(); return; }
  m = document.createElement('div');
  m.id = 'protomenu';
  m.innerHTML = `<h3>Variant</h3>${Object.entries(VARIANTS).map(([k, n]) => `<button class="${S.v === k ? 'on' : ''}" data-pm="v=${k}">${k} · ${n}</button>`).join('')}
    <h3>Keyboard</h3><button class="${S.kb === 'soft' ? 'on' : ''}" data-pm="kb=soft">On-screen + key bar</button><button class="${S.kb === 'hw' ? 'on' : ''}" data-pm="kb=hw">Hardware</button>
    <h3>Key flows</h3><ol>${FLOWS.map(([n, s]) => `<li><button data-pm-flow="${esc(s)}">${esc(n)}</button></li>`).join('')}</ol>
    <h3>State</h3><pre style="font-size:11px;white-space:pre-wrap">${esc(stateText())}</pre><button data-pm="reset">Reset</button> <button data-pm="close">Close</button>`;
  m.onclick = (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.dataset.pmFlow) { m.remove(); return runScript(b.dataset.pmFlow, true); }
    const v = b.dataset.pm;
    m.remove();
    if (v === 'reset') { seed(); defaults(); render(); } else if (v !== 'close') act('set', v);
  };
  document.body.appendChild(m);
}

// ---------------------------------------------------------------- events

function act(name, arg) {
  switch (name) {
    case 'agent': openAgent(arg); break;
    case 'tab': openTab(arg); break;
    case 'space': openSpace(arg); break;
    case 'newtab': newTab(false); break;
    case 'newtabin': S.space = arg; openSpace(arg); newTab(false); break;
    case 'split': S.overlay = null; newTab(true); break;
    case 'newspace': S.overlay = null; showToast('New space: the folder picker (⌘N on the desktop)'); break;
    case 'copymode': S.overlay = null; prefixKey('['); break;
    case 'machines': S.drawer = false; S.overlay = 'machines'; break;
    case 'keys': S.overlay = 'keys'; break;
    case 'drawer': S.drawer = !S.drawer; break;
    case 'sidebar': S.sidebar = !sidebarShown(); break;
    case 'browse':
      if (S.v === 'A') { if (dev().kind === 'ipad') S.sidebar = true; else S.drawer = true; }
      if (S.v === 'B') { S.bNav = 'list'; S.bTab = 'agents'; if (dev().kind === 'ipad') S.sidebar = true; }
      if (S.v === 'C' && dev().kind === 'iphone' && dev().orient === 'p') { /* the dock is always there */ }
      break;
    case 'spaces':
      if (S.v === 'B') { S.bTab = 'spaces'; S.bNav = 'list'; if (dev().kind === 'ipad') S.sidebar = true; else if (dev().orient === 'p') S.bNav = 'list'; }
      else if (S.v === 'C') { S.overlay = 'palette'; S.query = ''; }
      else { S.drawer = false; S.overlay = 'spaces'; }
      break;
    case 'palette': S.overlay = 'palette'; S.query = ''; closeKeyboard(); break;
    case 'panemap': S.overlay = 'panemap'; break;
    case 'pickpane': S.pane = arg; S.tabPane[S.tab] = arg; S.overlay = null; break;
    case 'close': S.overlay = null; S.callout = null; S.query = ''; break;
    case 'urgent': { const a = mostUrgent(); if (a) openAgent(a.id); break; }
    case 'prev': nextAgent(-1); break;
    case 'next': nextAgent(1); break;
    case 'back': S.bNav = 'list'; closeKeyboard(); break;
    case 'btab': if (S.bTab === arg && S.bNav === 'term') S.bNav = 'list'; S.bTab = arg; S.query = ''; break;
    case 'focuspane':
      if (S.sel) break;
      S.pane = arg; S.tabPane[S.tab] = arg;
      if (!S.kbOpen) openKeyboard();
      break;
    case 'choose': { const t = TERMS[S.pane]; if (t && t.ask) choose(t, agentByTerm(S.pane), +arg); break; }
    case 'key': termKey(S.pane, arg); break;
    case 'ctrl': S.ctrl = !S.ctrl; break;
    case 'shift': S.shift = !S.shift; break;
    case 'digits': S.digits = !S.digits; break;
    case 'hidekb': closeKeyboard(); break;
    case 'paste':
      if (navigator.clipboard && navigator.clipboard.readText) navigator.clipboard.readText().then((t) => { for (const c of t) termKey(S.pane, c === '\n' ? 'Enter' : c); render(); }).catch(() => showToast('Paste: the clipboard needs permission'));
      break;
    case 'latest': { const el = document.querySelector(`.term[data-term="${arg}"]`); if (el) el.scrollTop = el.scrollHeight; return; }
    case 'copy': copySelection(); break;
    case 'selall': { const t = TERMS[S.sel.tid]; S.sel = { tid: t.id, a: 0, b: t.lines.length - 1 }; break; }
    case 'selup': S.sel.a = Math.max(0, Math.min(S.sel.a, S.sel.b) - 1); break;
    case 'unsel': S.sel = null; break;
    case 'link': S.callout = { link: arg, x: 20, y: 120 }; break;
    case 'openlink': showToast('Opens in Safari'); S.callout = null; break;
    case 'copylink': showToast('Copied the link'); S.callout = null; break;
    case 'set': { const [k, v] = arg.split('='); S[k] = v; if (k === 'd') { S.sidebar = null; S.drawer = false; } if (k === 'v') { seed(); defaults(); } break; }
    case 'flow': return runScript(arg, true);
    case 'reset': seed(); defaults(); break;
    default: break;
  }
  render();
}

let suppressClick = false;
document.addEventListener('click', (e) => {
  if (suppressClick) { suppressClick = false; e.preventDefault(); return; }
  const sw = e.target.closest('[data-sw]');
  if (sw) {
    if (sw.dataset.sw === 'menu') return protoMenu();
    const keys = Object.keys(VARIANTS);
    return act('set', 'v=' + keys[(keys.indexOf(S.v) + +sw.dataset.sw + keys.length) % keys.length]);
  }
  if (e.target.closest('#protomenu')) return;
  const line = e.target.closest('.tl[data-tid]');
  if (S.sel && line && line.dataset.tid === S.sel.tid) { S.sel.b = +line.dataset.i; render(); return; }
  const el = e.target.closest('[data-act]');
  if (!el) return;
  if (el.tagName === 'INPUT') return;
  act(el.dataset.act, el.dataset.arg);
});

// long-press selects a line; a horizontal swipe on a [data-swipe] header goes to the next agent
let press = null;
document.addEventListener('pointerdown', (e) => {
  const line = e.target.closest('.tl[data-tid]');
  const swipe = e.target.closest('[data-swipe]');
  press = { x: e.clientX, y: e.clientY, swipe: !!swipe, timer: null };
  if (line) {
    press.timer = setTimeout(() => {
      S.sel = { tid: line.dataset.tid, a: +line.dataset.i, b: +line.dataset.i };
      S.callout = null; suppressClick = true;
      if (navigator.vibrate) navigator.vibrate(10);
      render();
    }, 450);
  }
});
document.addEventListener('pointermove', (e) => {
  if (press && press.timer && Math.hypot(e.clientX - press.x, e.clientY - press.y) > 10) { clearTimeout(press.timer); press.timer = null; }
});
document.addEventListener('pointerup', (e) => {
  if (!press) return;
  clearTimeout(press.timer);
  const dx = e.clientX - press.x;
  if (press.swipe && Math.abs(dx) > 60 && Math.abs(e.clientY - press.y) < 40) { suppressClick = true; nextAgent(dx < 0 ? 1 : -1); render(); }
  press = null;
});
document.addEventListener('pointercancel', () => { if (press) clearTimeout(press.timer); press = null; });

const KEYMAP = { Enter: 'Enter', Backspace: 'Backspace', Escape: 'Escape', Tab: 'Tab', ArrowUp: 'ArrowUp', ArrowDown: 'ArrowDown', ArrowLeft: 'ArrowLeft', ArrowRight: 'ArrowRight' };
function keyName(e) {
  if (e.ctrlKey && e.key.length === 1) return 'C-' + e.key.toLowerCase();
  if (KEYMAP[e.key]) return KEYMAP[e.key];
  if (e.key.length === 1 && !e.metaKey && !e.altKey) return e.key;
  return null;
}
document.addEventListener('keydown', (e) => {
  if (e.target.id === 'q') return;
  if (e.target.id === 'realkbd') {
    // printable keys and Backspace arrive as input events (so dictation and the on-screen keyboard work)
    const k = keyName(e);
    if (!k || ((k.length === 1 || k === 'Backspace') && !e.ctrlKey)) return;
    e.preventDefault(); termKey(S.pane, k); render(); return;
  }
  if (!S.kbOpen) {
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') { const keys = Object.keys(VARIANTS); act('set', 'v=' + keys[(keys.indexOf(S.v) + (e.key === 'ArrowRight' ? 1 : -1) + keys.length) % keys.length]); }
    if (e.key === 'Escape' && (S.overlay || S.drawer || S.sel)) { S.overlay = null; S.drawer = false; S.sel = null; render(); }
    return;
  }
  const k = keyName(e);
  if (!k) return;
  e.preventDefault();
  if (k === 'Escape' && S.sel) { S.sel = null; render(); return; }
  termKey(S.pane, k); render();
});
const realkbd = document.getElementById('realkbd');
realkbd.addEventListener('input', (e) => {
  if (e.inputType === 'deleteContentBackward') termKey(S.pane, 'Backspace');
  else if (e.inputType === 'insertLineBreak') termKey(S.pane, 'Enter');
  else if (e.data) for (const c of e.data) termKey(S.pane, c);
  realkbd.value = ' ';
  render();
});
realkbd.addEventListener('blur', () => { setTimeout(() => { if (document.activeElement !== realkbd && S.kbOpen) { S.kbOpen = false; render(); } }, 50); });

addEventListener('resize', () => render());
if (window.visualViewport) { visualViewport.addEventListener('resize', () => render()); visualViewport.addEventListener('scroll', () => render()); }

// ---------------------------------------------------------------- scripts (for flows and screenshots)

function runScript(script, reset) {
  if (reset) { seed(); defaults(); }
  for (const step of script.split(',').filter(Boolean)) {
    const [cmd, ...rest] = step.split(':');
    const arg = rest.join(':');
    if (cmd === 'open') openAgent(arg);
    else if (cmd === 'tab') openTab(arg);
    else if (cmd === 'kb') { S.kbOpen = true; if (REAL) openKeyboard(); }
    else if (cmd === 'key') termKey(S.pane, arg);
    else if (cmd === 'type') for (const c of arg) termKey(S.pane, c);
    else if (cmd === 'newtab') newTab(false);
    else if (cmd === 'scrollup') S.scrollUp = 640;
    else if (cmd === 'select') { const [tid, a, b] = arg.split(':'); S.sel = { tid, a: +a, b: +b, reveal: true }; }
    else if (cmd === 'attn') attention(arg);
    else if (cmd === 'prefix') S.prefix = true;
    else if (cmd === 'query') S.query = arg;
    else act(cmd, arg === '' ? undefined : arg);
  }
  render();
}

seed();
defaults();
if (P.get('s')) runScript(P.get('s'), false); else render();
