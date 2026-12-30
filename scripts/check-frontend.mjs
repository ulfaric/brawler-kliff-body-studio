#!/usr/bin/env node
// Zero-dependency offline frontend syntax, IPC-parity, and safety check.

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '..');

const GLOBAL_RECEIVERS = new Set(['window', 'globalThis', 'self', 'top', 'parent', 'frames']);
const BANNED_DIALOGS = new Set(['alert', 'confirm', 'prompt']);
const COND_KEYWORDS = new Set(['if', 'while', 'for', 'with']);
const REGEX_PREV_KEYWORDS = new Set([
  'return', 'throw', 'case', 'delete', 'void', 'typeof', 'yield', 'await',
  'in', 'instanceof', 'of', 'new', 'do', 'else',
]);
const REGEX_PREV_PUNCT = new Set([
  '(', '[', '{', ',', ';', ':', '?', '=', '==', '===', '!=', '!==',
  '!', '~', '+', '-', '*', '/', '%', '**', '&&', '||', '??', '&', '|', '^',
  '<', '<=', '>', '>=', '<<', '>>', '>>>', '+=', '-=', '*=', '/=', '%=', '=>',
  '...',
]);
const EXPR_BEFORE_BRACE_PUNCT = new Set([
  '(', '[', ',', ':', '=', '==', '===', '!=', '!==', '?', '&&', '||', '??',
  '!', '~', '+', '-', '*', '/', '%', '**', '...',
  '+=', '-=', '*=', '/=', '%=', '&', '|', '^',
  '<', '<=', '>', '>=', '<<', '>>', '>>>',
]);

function isIdentStart(ch) {
  return (ch >= 'A' && ch <= 'Z') || (ch >= 'a' && ch <= 'z') || ch === '_' || ch === '$';
}
function isIdentPart(ch) {
  return isIdentStart(ch) || (ch >= '0' && ch <= '9');
}

function unescapeSimpleString(raw) {
  return raw.replace(/\\(['"`\\])/g, '$1');
}

function decodeHtmlEntities(raw) {
  const named = { quot: '"', apos: "'", lt: '<', gt: '>', amp: '&' };
  return raw.replace(/&(quot|apos|lt|gt|amp|#(\d+)|#x([0-9a-fA-F]+));/gi, (full, name, dec, hex) => {
    if (dec !== undefined) {
      const cp = parseInt(dec, 10);
      return cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : full;
    }
    if (hex !== undefined) {
      const cp = parseInt(hex, 16);
      return cp >= 0 && cp <= 0x10ffff ? String.fromCodePoint(cp) : full;
    }
    return named[name.toLowerCase()] ?? full;
  });
}

function isDotPunct(tok) {
  return tok && tok.type === 'punct' && (tok.value === '.' || tok.value === '?.');
}

function tokenizeJs(src) {
  const tokens = [];
  const templateBraceStack = [];
  const parenStack = []; // true if ( opens if/while/for/with condition header
  const braceStack = []; // 'block' | 'expr'
  let i = 0;
  const n = src.length;

  function canStartRegex() {
    if (tokens.length === 0) return true;
    const prev = tokens[tokens.length - 1];
    if (prev.type === 'tpl-expr-start') return true;
    if (prev.type === 'ident') {
      if (isDotPunct(tokens[tokens.length - 2])) return false;
      return REGEX_PREV_KEYWORDS.has(prev.value);
    }
    if (prev.type === 'punct') {
      if (prev.value === ')' && prev.closesCond) return true;
      if (prev.value === '}' && prev.braceKind === 'block') return true;
      return REGEX_PREV_PUNCT.has(prev.value);
    }
    return false;
  }

  function classifyOpeningBrace() {
    if (tokens.length === 0) return 'block';
    const prev = tokens[tokens.length - 1];
    if (prev.type === 'ident') {
      const prev2 = tokens[tokens.length - 2];
      if (isDotPunct(prev2)) return 'block';
      if (
        prev2 && prev2.type === 'ident' &&
        (prev2.value === 'extends' || prev2.value === 'class' || prev2.value === 'new') &&
        !isDotPunct(tokens[tokens.length - 3])
      ) {
        return 'block';
      }
      if (
        prev.value === 'return' || prev.value === 'throw' || prev.value === 'yield' ||
        prev.value === 'await' || prev.value === 'case' || prev.value === 'in' ||
        prev.value === 'of' || prev.value === 'void' || prev.value === 'typeof' ||
        prev.value === 'delete' || prev.value === 'instanceof'
      ) {
        return 'expr';
      }
      return 'block';
    }
    if (prev.type === 'punct' && EXPR_BEFORE_BRACE_PUNCT.has(prev.value)) {
      return 'expr';
    }
    if (prev.type === 'tpl-expr-start') return 'expr';
    return 'block';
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
    // Regex literal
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
        tokens.push({ type: 'string', value: unescapeSimpleString(seg.text) });
      } else {
        tokens.push({ type: 'tpl-expr-start', value: '${' });
        templateBraceStack.push(0);
      }
      continue;
    }
    // Track parens for if/while/for/with condition headers
    if (ch === '(') {
      const prev = tokens[tokens.length - 1];
      const isCond = Boolean(
        prev && prev.type === 'ident' && COND_KEYWORDS.has(prev.value) && !isDotPunct(tokens[tokens.length - 2])
      );
      parenStack.push(isCond);
      tokens.push({ type: 'punct', value: '(' });
      i++;
      continue;
    }
    if (ch === ')') {
      const closesCond = parenStack.length > 0 ? parenStack.pop() : false;
      tokens.push({ type: 'punct', value: ')', closesCond });
      i++;
      continue;
    }
    // Track braces for template expressions and block vs object literal
    if (ch === '{') {
      if (templateBraceStack.length > 0) {
        templateBraceStack[templateBraceStack.length - 1]++;
      }
      braceStack.push(classifyOpeningBrace());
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
      const braceKind = braceStack.length > 0 ? braceStack.pop() : 'block';
      tokens.push({ type: 'punct', value: '}', braceKind });
      i++;
      continue;
    }
    // Private identifier (#foo) — single ES2022 lexical token
    if (ch === '#' && isIdentStart(src[i + 1])) {
      let j = i + 2;
      while (j < n && isIdentPart(src[j])) j++;
      tokens.push({ type: 'private-ident', value: src.slice(i, j) });
      i = j;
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
    if (tri === '===' || tri === '!==' || tri === '>>>' || tri === '...') {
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

function isGlobalReceiverChain(tokens, dotIdx) {
  // dotIdx points to the . or ?. immediately before the member name/bracket.
  let pos = dotIdx - 1;
  let seen = 0;
  while (pos >= 0) {
    const t = tokens[pos];
    if (!t || t.type !== 'ident' || !GLOBAL_RECEIVERS.has(t.value)) {
      return false;
    }
    seen++;
    if (isDotPunct(tokens[pos - 1])) {
      pos -= 2;
      continue;
    }
    return seen > 0;
  }
  return false;
}

function analyzeJsTokens(tokens) {
  const invokeCmds = new Set();
  const bannedDialogs = [];

  for (let i = 0; i < tokens.length; i++) {
    const tok = tokens[i];

    // Detect computed global member calls: window["alert"]("x"), window?.["alert"]("x")
    if (
      tok.type === 'ident' &&
      GLOBAL_RECEIVERS.has(tok.value) &&
      (!isDotPunct(tokens[i - 1]) || isGlobalReceiverChain(tokens, i - 1))
    ) {
      let idx = i + 1;
      if (tokens[idx] && tokens[idx].type === 'punct' && tokens[idx].value === '?.') {
        idx++;
      }
      if (
        tokens[idx] && tokens[idx].type === 'punct' && tokens[idx].value === '[' &&
        tokens[idx + 1] && tokens[idx + 1].type === 'string' &&
        BANNED_DIALOGS.has(tokens[idx + 1].value) &&
        tokens[idx + 2] && tokens[idx + 2].type === 'punct' && tokens[idx + 2].value === ']'
      ) {
        let callIdx = idx + 3;
        if (tokens[callIdx] && tokens[callIdx].type === 'punct' && tokens[callIdx].value === '?.') {
          callIdx++;
        }
        if (tokens[callIdx] && tokens[callIdx].type === 'punct' && tokens[callIdx].value === '(') {
          bannedDialogs.push(`${tok.value}["${tokens[idx + 1].value}"](...)`);
        }
      }
    }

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

    // Detect banned blocking dialogs (bare or global-receiver chain qualified)
    if (BANNED_DIALOGS.has(tok.value)) {
      const prev = tokens[i - 1];
      // Skip function declarations: function alert() {}
      if (prev && prev.type === 'ident' && prev.value === 'function') continue;

      if (!isDotPunct(prev)) {
        bannedDialogs.push(`${tok.value}(...)`);
      } else if (isGlobalReceiverChain(tokens, i - 1)) {
        const recv = tokens[i - 2];
        bannedDialogs.push(`${recv.value}.${tok.value}(...)`);
      }
    }
  }

  return { invokeCmds, bannedDialogs };
}

function scanHtml(html) {
  const scripts = [];
  const inlineHandlers = [];
  let i = 0;
  const n = html.length;

  while (i < n) {
    if (html[i] !== '<') {
      i++;
      continue;
    }
    // HTML comment <!-- ... -->
    if (html.startsWith('<!--', i)) {
      const end = html.indexOf('-->', i + 4);
      i = end === -1 ? n : end + 3;
      continue;
    }
    // Closing tag or declaration <! ... > / <? ... ?>
    if (html[i + 1] === '/' || html[i + 1] === '!' || html[i + 1] === '?') {
      const gt = html.indexOf('>', i + 2);
      i = gt === -1 ? n : gt + 1;
      continue;
    }
    // Real start tag name
    let j = i + 1;
    if (!/[A-Za-z]/.test(html[j] || '')) {
      i++;
      continue;
    }
    while (j < n && /[A-Za-z0-9:-]/.test(html[j])) j++;
    const tagName = html.slice(i + 1, j).toLowerCase();

    // Parse attributes up to closing >
    while (j < n) {
      while (j < n && /\s/.test(html[j])) j++;
      if (j >= n || html[j] === '>') {
        j++;
        break;
      }
      if (html[j] === '/' && html[j + 1] === '>') {
        j += 2;
        break;
      }
      // Attribute name (HTML5 "Before attribute name state": leading = is part of attr name)
      const attrStart = j;
      if (html[j] === '=') j++;
      while (j < n && !/[\s=/>"'`]/.test(html[j])) j++;
      if (j === attrStart) {
        j++;
        continue;
      }
      const attrName = html.slice(attrStart, j).toLowerCase();
      while (j < n && /\s/.test(html[j])) j++;
      let attrVal = '';
      if (html[j] === '=') {
        j++;
        while (j < n && /\s/.test(html[j])) j++;
        if (html[j] === '"' || html[j] === "'") {
          const q = html[j++];
          const valStart = j;
          while (j < n && html[j] !== q) j++;
          attrVal = html.slice(valStart, j);
          if (html[j] === q) j++;
        } else {
          const valStart = j;
          while (j < n && !/[\s"'=<>`]/.test(html[j])) j++;
          attrVal = html.slice(valStart, j);
        }
      }
      if (/^on[a-z]+$/.test(attrName) && attrVal) {
        inlineHandlers.push({ attr: attrName, value: decodeHtmlEntities(attrVal) });
      }
    }

    i = j;
    if (tagName === 'script') {
      const closeMatch = /<\/script\s*>/i.exec(html.slice(i));
      if (!closeMatch) {
        scripts.push(html.slice(i));
        i = n;
      } else {
        scripts.push(html.slice(i, i + closeMatch.index));
        i += closeMatch.index + closeMatch[0].length;
      }
    }
  }

  return { scripts, inlineHandlers };
}

function checkHtmlAndJs(html, { runNodeCheck = true } = {}) {
  const { scripts, inlineHandlers } = scanHtml(html);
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
    const res = analyzeJsTokens(tokenizeJs(js));
    for (const c of res.invokeCmds) invokeCmds.add(c);
    for (const d of res.bannedDialogs) bannedDialogs.push(`script#${idx + 1}: ${d}`);
  }

  for (const h of inlineHandlers) {
    const res = analyzeJsTokens(tokenizeJs(h.value));
    for (const c of res.invokeCmds) invokeCmds.add(c);
    for (const d of res.bannedDialogs) bannedDialogs.push(`inline ${h.attr}: ${d}`);
  }

  const muskanHits = /muskan|muscan/i.test(html);
  return { scriptCount: scripts.length, invokeCmds, bannedDialogs, muskanHits };
}

function stripRustComments(src) {
  let out = '';
  let i = 0;
  const n = src.length;
  let blockDepth = 0;

  while (i < n) {
    const ch = src[i];
    const next = src[i + 1];

    if (blockDepth > 0) {
      if (ch === '/' && next === '*') {
        blockDepth++;
        i += 2;
      } else if (ch === '*' && next === '/') {
        blockDepth--;
        i += 2;
        if (blockDepth === 0) out += ' ';
      } else {
        i++;
      }
      continue;
    }

    if (ch === '/' && next === '/') {
      i += 2;
      while (i < n && src[i] !== '\n' && src[i] !== '\r') i++;
      out += ' ';
      continue;
    }
    if (ch === '/' && next === '*') {
      blockDepth = 1;
      i += 2;
      continue;
    }
    // Raw string literal: r"...", r#"..."#, br"...", br#"..."#
    if (
      (ch === 'r' && (next === '"' || next === '#')) ||
      (ch === 'b' && next === 'r' && (src[i + 2] === '"' || src[i + 2] === '#'))
    ) {
      let j = ch === 'b' ? i + 2 : i + 1;
      let hashes = 0;
      while (src[j] === '#') {
        hashes++;
        j++;
      }
      if (src[j] === '"') {
        const close = '"' + '#'.repeat(hashes);
        const end = src.indexOf(close, j + 1);
        const stop = end === -1 ? n : end + close.length;
        out += src.slice(i, stop);
        i = stop;
        continue;
      }
    }
    // Char / byte-char literal: 'a', '\n', '"', b'"' (skip lifetimes like 'a: &str)
    if (ch === "'" || (ch === 'b' && next === "'")) {
      const q = ch === 'b' ? i + 1 : i;
      if (src[q + 1] === '\\') {
        let j = q + 2;
        if (src[j] === 'u' && src[j + 1] === '{') {
          const closeBrace = src.indexOf('}', j + 2);
          if (closeBrace !== -1 && src[closeBrace + 1] === "'") {
            out += src.slice(i, closeBrace + 2);
            i = closeBrace + 2;
            continue;
          }
        } else if (src[j] === 'x' && j + 3 < n && src[j + 3] === "'") {
          out += src.slice(i, j + 4);
          i = j + 4;
          continue;
        } else if (j + 1 < n && src[j + 1] === "'") {
          out += src.slice(i, j + 2);
          i = j + 2;
          continue;
        }
      } else if (q + 2 < n && src[q + 2] === "'") {
        out += src.slice(i, q + 3);
        i = q + 3;
        continue;
      }
    }
    if (ch === '"') {
      out += ch;
      i++;
      while (i < n) {
        const sc = src[i];
        out += sc;
        i++;
        if (sc === '\\' && i < n) {
          out += src[i];
          i++;
          continue;
        }
        if (sc === '"') break;
      }
      continue;
    }
    out += ch;
    i++;
  }
  return out;
}

function extractRustHandlerCommands(libRs) {
  const clean = stripRustComments(libRs);
  const m = clean.match(/generate_handler!\s*\[([\s\S]*?)\]/);
  if (!m) throw new Error('Could not find generate_handler![...] in src-tauri/src/lib.rs');
  const cmds = new Set();
  for (const part of m[1].split(',')) {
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
    ['<script>window.alert("x")</script>', 'dialog'],
    ['<script>globalThis.confirm("x")</script>', 'dialog'],
    ['<script>self.prompt("x")</script>', 'dialog'],
    ['<script>top.alert("x")</script>', 'dialog'],
    ['<script>parent.alert("x")</script>', 'dialog'],
    ['<script>frames.alert("x")</script>', 'dialog'],
    ['<script>window?.alert("x")</script>', 'dialog'],
    ['<script>window.window.alert("x")</script>', 'dialog'],
    ['<script>globalThis.self.alert("x")</script>', 'dialog'],
    ['<script>window["alert"]("x")</script>', 'dialog'],
    ['<script>window?.["alert"]("x")</script>', 'dialog'],
    ['<script>o.in / 2; alert("boom")</script>', 'dialog'],
    ['<script>o.return / 2; alert("boom")</script>', 'dialog'],
    ['<script>if (x) /"/.test(s); alert("boom")</script>', 'dialog'],
    ['<script>{ let a = 1; } /"/.test(s); alert("boom")</script>', 'dialog'],
    ["<script>[...alert('x')]</script>", 'dialog'],
    ['<script>const s = `${alert("x")}`;</script>', 'dialog'],
    ['<script>const s = `a ${`${confirm("y")}`} b`;</script>', 'dialog'],
    ['<script>const r = /foo/; alert?.("x");</script>', 'dialog'],
    ['<button onclick="alert(1)">x</button>', 'dialog'],
    ['<button onclick=alert(1)>x</button>', 'dialog'],
    ['<button /onclick="alert(1)">x</button>', 'dialog'],
    ['<button onclick="alert&#40;1&#41;">x</button>', 'dialog'],
    ['<button onclick="alert&#x28;1&#x29;">x</button>', 'dialog'],
    ['<button = onclick="alert(1)">x</button>', 'dialog'],
    ['<script>const f = () => { return 1; }\n/"/.test(s); alert("boom")</script>', 'dialog'],
    ['<script>const x = void { a: 1 } / 2; alert("boom"); const z = 1 / 2;</script>', 'dialog'],
    ['<script>const x = a instanceof {} / 2; alert("boom"); const z = 1 / 2;</script>', 'dialog'],
    ['<script>if (a) { alert("x")\n{ const y = 1; } }</script>', 'dialog'],
    ['<script>if (a) { alert(msg)\n{ const y = 1; } }</script>', 'dialog'],
    ['<script>if (a) { alert()\n{ const y = 1; } }</script>', 'dialog'],
    ['<script>const o = { a: foo(1, alert("boom")) };</script>', 'dialog'],
    ['<script>switch (x) { case 1: { alert("boom"); break; } }</script>', 'dialog'],
    ['<script>const o = { class: 1, fn() { alert("boom"); } };</script>', 'dialog'],
    ['<script>class A extends (() => { alert("boom"); return Error; })() {}</script>', 'dialog'],
    ['<script>const of = Error; class A extends of {} /"/.test(s); alert("boom")</script>', 'dialog'],
    ['<script>const s = ""; class of {} /"/.test(s); alert("boom")</script>', 'dialog'],
    ['<script>function of() { return Error; } const s = ""; class A extends new of {} /"/.test(s); alert("boom")</script>', 'dialog'],
    ['<script>class C { #extends; m() { const x = #extends in {} / 2; alert("boom"); const z = 1 / 2; } }</script>', 'dialog'],
    ['<script>class C { static #of = Error; m() { class A extends C.#of {} /"/.test(s); alert("boom"); } }</script>', 'dialog'],
    ['<script>class C { #in = 10; m() { const x = this.#in / 2; alert("boom"); const z = 1 / 2; } }</script>', 'dialog'],
    ['<!-- <script> --><button onclick="alert(1)">x</button><script></script>', 'dialog'],
    ["<script>TAURI.core.invoke('fake_cmd')</script>", 'invoke'],
    ["<script>window.__TAURI__.core.invoke('fake_cmd2')</script>", 'invoke'],
    ["<script>invoke?.('fake_cmd3')</script>", 'invoke'],
    ['<script>invoke(`fake_cmd4`)</script>', 'invoke'],
    ["<script>[...invoke('fake_cmd5')]</script>", 'invoke'],
    ['<button onclick="invoke(\'fake_cmd6\')">x</button>', 'invoke'],
  ];
  for (const [html, kind] of positives) {
    const r = checkHtmlAndJs(html, { runNodeCheck: false });
    if (kind === 'dialog') {
      assert(r.bannedDialogs.length > 0, `expected banned dialog detection for: ${html}`);
    } else {
      assert(r.invokeCmds.size === 1, `expected 1 invoke cmd for: ${html}, got ${[...r.invokeCmds]}`);
    }
  }

  // Negative cases (must NOT false-positive)
  const negatives = [
    '<script>foo.confirm("ok")</script>',
    '<script>obj?.alert("ok")</script>',
    '<script>obj.window.alert("ok")</script>',
    '<script>function confirm(x) { return x; }</script>',
    '<script>class C { #alert() {} m() { this.#alert("ok"); } }</script>',
    '<script>if (true) /alert("not_a_call")/.test("a");</script>',
    '<script>// alert("commented")\n/* prompt("block") */</script>',
    '<script>const s = "prompt()"; const t = "invoke(\'fake_cmd\')";</script>',
    "<script>const m = `plain template alert(1) invoke('nope')`;</script>",
    '<script>const re = /^Bip01 [LR] Chest$/i; foo.prompt();</script>',
    '<button onclick="/* alert(1) */">x</button>',
    '<p>Example: onclick="alert(1)"</p>',
    '<button onclick="alert&amp;#40;1&amp;#41;">x</button>',
    '<div "bar"></div><script></script>',
    '<!-- <script>alert("in-comment")</script> --><script></script>',
  ];
  for (const html of negatives) {
    const r = checkHtmlAndJs(html, { runNodeCheck: false });
    assert(r.bannedDialogs.length === 0, `false-positive dialog on: ${html} -> ${r.bannedDialogs}`);
    assert(r.invokeCmds.size === 0, `false-positive invoke on: ${html} -> ${[...r.invokeCmds]}`);
  }

  // Rust comment (including nested block comments), char/raw-string literals, preceded fake + module path
  const rustCmds = extractRustHandlerCommands(
    'const Q: char = \'"\';\nlet s = r#"\\"#;\n// generate_handler![fake_cmd]\ntauri::generate_handler![\n  // [note]\n  /* outer /* inner */ ghost_cmd, */\n  mod_a::real_cmd,\n  other_cmd,\n]'
  );
  assert(
    rustCmds.size === 2 && rustCmds.has('real_cmd') && rustCmds.has('other_cmd'),
    `unexpected rust cmds: ${[...rustCmds]}`
  );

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
