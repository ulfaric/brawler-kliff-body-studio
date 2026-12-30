#!/usr/bin/env node
// Zero-dependency offline frontend syntax, IPC-parity, and safety check.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

const GLOBAL_RECEIVERS = new Set(['window', 'globalThis', 'self', 'top', 'parent']);
const BANNED_DIALOGS = new Set(['alert', 'confirm', 'prompt']);
const REGEX_PREV_KEYWORDS = new Set([
  'return', 'throw', 'case', 'delete', 'void', 'typeof', 'yield', 'await',
  'in', 'instanceof', 'of', 'new', 'do', 'else',
]);
const REGEX_PREV_PUNCT = new Set([
  '(', '[', '{', ',', ';', ':', '?', '=', '==', '===', '!=', '!==',
  '!', '~', '+', '-', '*', '/', '%', '**', '&&', '||', '??', '&', '|', '^',
  '<', '<=', '>', '>=', '<<', '>>', '>>>', '+=', '-=', '*=', '/=', '%=', '=>',
]);

function isIdentStart(ch) {
  return (ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z') || ch === '_' || ch === '$';
}
function isIdentPart(ch) {
  return isIdentStart(ch) || (ch >= '0' && ch <= '9');
}

function unescapeSimpleString(raw) {
  // Sufficient for static command names; preserves literal text safely.
  return raw.replace(/\\(['"`\\])/g, '$1');
}

function tokenizeJs(src) {
  const tokens = [];
  const templateBraceStack = [];
  let i = 0;
  const n = src.length;

  function canStartRegex() {
    if (tokens.length === 0) return true;
    const prev = tokens[tokens.length - 1];
    if (prev.type === 'punct') return REGEX_PREV_PUNCT.has(prev.value);
    if (prev.type === 'ident') return REGEX_PREV_KEYWORDS.has(prev.value);
    if (prev.type === 'tpl-expr-start') return true;
    return false;
  }

  function readTemplateTail(startIndex) {
    let j = startIndex;
    let text = '';
    while (j < n) {
      const ch = src[j];
      if (ch === '\\' && j + 1 < n) {
        text += ch + src[j + 1];
        j += 2;
        continue;
      }
      if (ch === '`') {
        return { end: j + 1, text, hasExpr: false };
      }
      if (ch === '$' && src[j + 1] === '{') {
        return { end: j + 2, text, hasExpr: true };
      }
      text += ch;
      j++;
    }
    return { end: j, text, hasExpr: false };
  }

  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];

    // Whitespace
    if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === '\f' || ch === '\v') {
      i++;
      continue;
    }
    // Line comment
    if (ch === '/' && next === '/') {
      i += 2;
      while (i < n && src[i] !== '\n' && src[i] !== '\r') i++;
      continue;
    }
    // Block comment
    if (ch === '/' && next === '*') {
      i += 2;
      while (i < n && !(src[i] === '*' && src[i + 1] === '/')) i++;
      i += 2;
      continue;
    }
    // Regex literal (prevents quotes/slashes inside regexes from breaking tokenization)
    if (ch === '/' && canStartRegex()) {
      let j = i + 1;
      let inClass = false;
      while (j < n) {
        const rc = src[j];
        if (rc === '\\' && j + 1 < n) {
          j += 2;
          continue;
        }
        if (rc === '[') inClass = true;
        else if (rc === ']') inClass = false;
        else if (rc === '/' && !inClass) {
          j++;
          while (j < n && isIdentPart(src[j])) j++;
          break;
        }
        j++;
      }
      tokens.push({ type: 'regex', value: src.slice(i, j) });
      i = j;
      continue;
    }
    // Single or double quoted string
    if (ch === "'" || ch === '"') {
      const quote = ch;
      let j = i + 1;
      let raw = '';
      while (j < n) {
        const sc = src[j];
        if (sc === '\\' && j + 1 < n) {
          raw += sc + src[j + 1];
          j += 2;
          continue;
        }
        if (sc === quote) {
          j++;
          break;
        }
        raw += sc;
        j++;
      }
      tokens.push({ type: 'string', value: unescapeSimpleString(raw) });
      i = j;
      continue;
    }
    // Template literal
    if (ch === '`') {
      const seg = readTemplateTail(i + 1);
      i = seg.end;
      if (!seg.hasExpr) {
        tokens.push({ type: 'string', value: unescapeSimpleString(seg.text), fromTemplate: true });
      } else {
        tokens.push({ type: 'tpl-expr-start', value: '${' });
        templateBraceStack.push(0);
      }
      continue;
    }
    // Track nested braces inside template expressions
    if (ch === '{') {
      if (templateBraceStack.length > 0) {
        templateBraceStack[templateBraceStack.length - 1]++;
      }
      tokens.push({ type: 'punct', value: '{' });
      i++;
      continue;
    }
    if (ch === '}') {
      if (templateBraceStack.length > 0) {
        const top = templateBraceStack.length - 1;
        if (templateBraceStack[top] === 0) {
          tokens.push({ type: 'tpl-expr-end', value: '}' });
          const seg = readTemplateTail(i + 1);
          i = seg.end;
          if (!seg.hasExpr) {
            templateBraceStack.pop();
          } else {
            tokens.push({ type: 'tpl-expr-start', value: '${' });
          }
          continue;
        }
        templateBraceStack[top]--;
      }
      tokens.push({ type: 'punct', value: '}' });
      i++;
      continue;
    }
    // Identifier / keyword
    if (isIdentStart(ch)) {
      let j = i + 1;
      while (j < n && isIdentPart(src[j])) j++;
      tokens.push({ type: 'ident', value: src.slice(i, j) });
      i = j;
      continue;
    }
    // Number literal
    if (ch >= '0' && ch <= '9') {
      let j = i + 1;
      while (j < n && (isIdentPart(src[j]) || src[j] === '.')) j++;
      tokens.push({ type: 'number', value: src.slice(i, j) });
      i = j;
      continue;
    }
    // Multi-char punctuation
    const tri = src.slice(i, i + 3);
    if (tri === '===' || tri === '!==' || tri === '>>>') {
      tokens.push({ type: 'punct', value: tri });
      i += 3;
      continue;
    }
    const two = src.slice(i, i + 2);
    if (
      two === '?.' || two === '=>' || two === '==' || two === '!=' ||
      two === '<=' || two === '>=' || two === '&&' || two === '||' ||
      two === '??' || two === '++' || two === '--' || two === '**' ||
      two === '<<' || two === '>>' || two === '+=' || two === '-=' ||
      two === '*=' || two === '/=' || two === '%='
    ) {
      tokens.push({ type: 'punct', value: two });
      i += 2;
      continue;
    }
    tokens.push({ type: 'punct', value: ch });
    i++;
  }
  return tokens;
}

function isDotPunct(tok) {
  return tok && tok.type === 'punct' && (tok.value === '.' || tok.value === '?.');
}

function analyzeJsTokens(tokens) {
  const invokeCmds = new Set();
  const bannedDialogs = [];

  for (let i = 0; i < tokens.length; i++) {
    const tok = tokens[i];
    if (tok.type !== 'ident') continue;

    // Look ahead for optional ?. and (
    let callIdx = i + 1;
    if (tokens[callIdx] && tokens[callIdx].type === 'punct' && tokens[callIdx].value === '?.') {
      callIdx++;
    }
    const isCall = tokens[callIdx] && tokens[callIdx].type === 'punct' && tokens[callIdx].value === '(';
    if (!isCall) continue;

    // Detect invoke('cmd') / invoke?.('cmd') / TAURI.core.invoke('cmd') / window.__TAURI__.core.invoke('cmd')
    if (tok.value === 'invoke') {
      const argTok = tokens[callIdx + 1];
      if (argTok && argTok.type === 'string' && /^[A-Za-z0-9_]+$/.test(argTok.value)) {
        // Check receiver chain if qualified
        if (!isDotPunct(tokens[i - 1])) {
          invokeCmds.add(argTok.value);
        } else {
          const recv = tokens[i - 2];
          if (recv && recv.type === 'ident' && recv.value === 'core') {
            invokeCmds.add(argTok.value);
          }
        }
      }
    }

    // Detect banned blocking dialogs (bare or global-receiver qualified)
    if (BANNED_DIALOGS.has(tok.value)) {
      if (!isDotPunct(tokens[i - 1])) {
        bannedDialogs.push(`${tok.value}(...)`);
      } else {
        const recv = tokens[i - 2];
        const beforeRecv = tokens[i - 3];
        if (recv && recv.type === 'ident' && GLOBAL_RECEIVERS.has(recv.value) && !isDotPunct(beforeRecv)) {
          bannedDialogs.push(`${recv.value}.${tok.value}(...)`);
        }
      }
    }
  }

  return { invokeCmds, bannedDialogs };
}

function extractScriptBlocks(html) {
  const blocks = [];
  const re = /<script\b[^>]*>([\s\S]*?)<\/script>/gi;
  let m;
  while ((m = re.exec(html)) !== null) {
    blocks.push(m[1]);
  }
  return blocks;
}

function scanHtmlInlineHandlers(html) {
  const stripped = html
    .replace(/<script\b[^>]*>[\s\S]*?<\/script>/gi, '')
    .replace(/<!--[\s\S]*?-->/g, '');
  const hits = [];
  const attrRe = /\bon[a-z]+\s*=\s*(?:"([^"]*)"|'([^']*)')/gi;
  let m;
  while ((m = attrRe.exec(stripped)) !== null) {
    const val = m[1] ?? m[2] ?? '';
    if (/\b(?:alert|confirm|prompt)\s*(?:\?\.)?\s*\(/.test(val)) {
      hits.push(m[0].trim());
    }
  }
  return hits;
}

function checkHtmlAndJs(html, { runNodeCheck = true } = {}) {
  const scripts = extractScriptBlocks(html);
  const invokeCmds = new Set();
  const bannedDialogs = [];

  for (let idx = 0; idx < scripts.length; idx++) {
    const js = scripts[idx];
    if (runNodeCheck) {
      const tmpJs = path.join(os.tmpdir(), `bk_fe_check_${process.pid}_${idx}_${Date.now()}.js`);
      fs.writeFileSync(tmpJs, js, 'utf8');
      try {
        execFileSync(process.execPath, ['--check', tmpJs], { stdio: 'inherit' });
      } finally {
        try {
          fs.unlinkSync(tmpJs);
        } catch {
          // ignore cleanup failure
        }
      }
    }
    const tokens = tokenizeJs(js);
    const res = analyzeJsTokens(tokens);
    for (const c of res.invokeCmds) invokeCmds.add(c);
    for (const d of res.bannedDialogs) bannedDialogs.push(`script#${idx + 1}: ${d}`);
  }

  for (const h of scanHtmlInlineHandlers(html)) {
    bannedDialogs.push(`inline handler: ${h}`);
  }

  const muskanHits = /muskan|muscan/i.test(html);
  return { scriptCount: scripts.length, invokeCmds, bannedDialogs, muskanHits };
}

function extractRustHandlerCommands(libRs) {
  const m = libRs.match(/generate_handler!\s*\[([\s\S]*?)\]/);
  if (!m) throw new Error('Could not find generate_handler![...] in src-tauri/src/lib.rs');
  const noComments = m[1].replace(/\/\/[^\r\n]*|\/\*[\s\S]*?\*\//g, ' ');
  const cmds = new Set();
  for (const part of noComments.split(',')) {
    const trimmed = part.trim();
    if (!trimmed) continue;
    const leaf = trimmed.split('::').pop().trim();
    if (/^[A-Za-z_][A-Za-z0-9_]*$/.test(leaf)) cmds.add(leaf);
  }
  return cmds;
}

function runSelfTest() {
  const assert = (cond, msg) => {
    if (!cond) throw new Error(`self-test failed: ${msg}`);
  };

  // Positive cases (must be caught)
  const positives = [
    ['window.alert("x")', 'dialog'],
    ['globalThis.confirm("x")', 'dialog'],
    ['self.prompt("x")', 'dialog'],
    ['top.alert("x")', 'dialog'],
    ['parent.alert("x")', 'dialog'],
    ['window?.alert("x")', 'dialog'],
    ['const s = `${alert("x")}`;', 'dialog'],
    ['const s = `a ${`${confirm("y")}`} b`;', 'dialog'],
    ['const r = /foo/; alert?.("x");', 'dialog'],
    ['<button onclick="alert(1)">x</button>', 'html-dialog'],
    ["TAURI.core.invoke('fake_cmd')", 'invoke'],
    ["window.__TAURI__.core.invoke('fake_cmd2')", 'invoke'],
    ["invoke?.('fake_cmd3')", 'invoke'],
    ['invoke(`fake_cmd4`)', 'invoke'],
  ];
  for (const [sample, kind] of positives) {
    const html = kind === 'html-dialog' ? sample : `<script>${sample}</script>`;
    const r = checkHtmlAndJs(html, { runNodeCheck: false });
    if (kind === 'dialog' || kind === 'html-dialog') {
      assert(r.bannedDialogs.length > 0, `expected banned dialog detection for: ${sample}`);
    } else {
      assert(r.invokeCmds.size === 1, `expected 1 invoke cmd for: ${sample}, got ${[...r.invokeCmds]}`);
    }
  }

  // Negative cases (must NOT false-positive)
  const negatives = [
    'foo.confirm("ok")',
    'obj?.alert("ok")',
    '// alert("commented")\n/* prompt("block") */',
    'const s = "prompt()"; const t = "invoke(\'fake_cmd\')";',
    'const m = `plain template alert(1) invoke(\'nope\')`;',
    'const re = /^Bip01 [LR] Chest$/i; foo.prompt();',
  ];
  for (const sample of negatives) {
    const r = checkHtmlAndJs(`<script>${sample}</script>`, { runNodeCheck: false });
    assert(r.bannedDialogs.length === 0, `false-positive dialog on: ${sample} -> ${r.bannedDialogs}`);
    assert(r.invokeCmds.size === 0, `false-positive invoke on: ${sample} -> ${[...r.invokeCmds]}`);
  }

  // Rust comment + module path extraction
  const rustCmds = extractRustHandlerCommands(
    'tauri::generate_handler![\n  // ignored_cmd,\n  /* also_ignored, */\n  mod_a::real_cmd,\n  other_cmd,\n]'
  );
  assert(rustCmds.size === 2 && rustCmds.has('real_cmd') && rustCmds.has('other_cmd'), 'rust handler parse');

  console.log('check-frontend --self-test: OK');
}

if (process.argv.includes('--self-test')) {
  runSelfTest();
  process.exit(0);
}

const indexPath = path.join(repoRoot, 'frontend', 'index.html');
const libPath = path.join(repoRoot, 'src-tauri', 'src', 'lib.rs');
const html = fs.readFileSync(indexPath, 'utf8');
const libRs = fs.readFileSync(libPath, 'utf8');

const fe = checkHtmlAndJs(html, { runNodeCheck: true });
if (fe.scriptCount === 0) {
  console.error('Could not find any <script> block in frontend/index.html');
  process.exit(1);
}
const beCmds = extractRustHandlerCommands(libRs);

const missingInBe = [...fe.invokeCmds].filter(c => !beCmds.has(c)).sort();
const missingInFe = [...beCmds].filter(c => !fe.invokeCmds.has(c)).sort();
if (missingInBe.length > 0 || missingInFe.length > 0) {
  console.error('Frontend/backend IPC command mismatch:');
  if (missingInBe.length > 0) console.error(`  Missing in lib.rs: ${missingInBe.join(', ')}`);
  if (missingInFe.length > 0) console.error(`  Unused in frontend: ${missingInFe.join(', ')}`);
  process.exit(1);
}

if (fe.bannedDialogs.length > 0) {
  console.error('Banned blocking dialog calls found in frontend/index.html:');
  for (const d of fe.bannedDialogs) console.error(`  - ${d}`);
  process.exit(1);
}

if (fe.muskanHits) {
  console.error('Banned Muskan references found in frontend/index.html');
  process.exit(1);
}

console.log(
  `frontend IPC-parity & safety: OK (${fe.scriptCount} script block(s), ${fe.invokeCmds.size} commands matched, node --check passed)`
);
