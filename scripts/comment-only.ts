#!/usr/bin/env bun
// Classifies whether a git diff changes only comments, so CI can stand down
// compile, browser and probe jobs for comment-only pull requests and merge
// groups. Every unsupported file, parse failure, add/delete/rename, mode
// change, or binary content returns false: the fast path must fail closed,
// because a wrongly skipped gate is worse than a slow one.
//
// Usage: bun scripts/comment-only.ts <base-rev> <head-rev>
// Prints "true" or "false" on stdout (always exit 0). Diagnostics go to stderr.

type Family =
  | 'rust'
  | 'js'
  | 'svelte'
  | 'css'
  | 'shell'
  | 'toml'
  | 'yaml'
  | 'unit'
  | 'caddy'
  | 'gitignore';

class Mask {
  code = '';
  line = 0;
  protectedLines = new Set<number>();
  commentedLines = new Set<number>();

  add(text: string): void {
    this.code += text;
    for (let i = 0; i < text.length; i++) if (text.charCodeAt(i) === 10) this.line++;
  }

  markCommented(): void {
    this.commentedLines.add(this.line);
  }

  markProtected(start: number, end: number): void {
    for (let i = start; i <= end; i++) this.protectedLines.add(i);
  }

  normalized(): string[] {
    const lines = this.code.split('\n');
    const out: string[] = [];
    for (let i = 0; i < lines.length; i++) {
      let line = lines[i];
      const protectedLine = this.protectedLines.has(i);
      // A removed comment can leave the whitespace before it on a line that is
      // partly inside a multiline literal; trim that trailing whitespace even
      // there, while keeping blank lines inside the literal significant.
      if (this.commentedLines.has(i)) line = line.replace(/[ \t]+$/, '');
      if (!protectedLine && line.trim() === '') continue;
      // The prefix distinguishes a whitespace-only line inside a multiline
      // literal from an ordinary blank line; dropping either could hide a
      // literal-content change.
      out.push(`${protectedLine ? 'P' : 'C'}:${line}`);
    }
    return out;
  }
}

function sameLines(a: string[], b: string[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false;
  return true;
}

const isIdent = (c: string | undefined): boolean => c !== undefined && /[A-Za-z0-9_]/.test(c);
const isJsIdentStart = (c: string): boolean => /[A-Za-z_$]/.test(c);
const isJsIdentPart = (c: string): boolean => /[A-Za-z0-9_$]/.test(c);

function scanRust(text: string, mask: Mask): boolean {
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === '\n') {
      mask.add('\n');
      i++;
      continue;
    }
    if (c === '/' && text[i + 1] === '/') {
      mask.markCommented();
      mask.add(' ');
      i += 2;
      while (i < text.length && text[i] !== '\n') i++;
      continue;
    }
    if (c === '/' && text[i + 1] === '*') {
      mask.markCommented();
      mask.add(' ');
      i += 2;
      let depth = 1;
      while (i < text.length && depth > 0) {
        if (text[i] === '\n') {
          mask.add('\n');
          i++;
          continue;
        }
        if (text[i] === '/' && text[i + 1] === '*') {
          depth++;
          i += 2;
          continue;
        }
        if (text[i] === '*' && text[i + 1] === '/') {
          depth--;
          i += 2;
          continue;
        }
        i++;
      }
      if (depth > 0) return false;
      mask.markCommented();
      continue;
    }
    if (c === 'r' || ((c === 'b' || c === 'c') && text[i + 1] === 'r')) {
      if (!isIdent(text[i - 1])) {
        let j = i;
        if (text[j] === 'b' || text[j] === 'c') j++;
        if (text[j] === 'r') j++;
        let hashes = 0;
        while (text[j] === '#') {
          hashes++;
          j++;
        }
        if (text[j] === '"') {
          const startLine = mask.line;
          const endToken = `"${'#'.repeat(hashes)}`;
          mask.add(text.slice(i, j + 1));
          let k = j + 1;
          let closed = false;
          while (k < text.length) {
            if (text.startsWith(endToken, k)) {
              mask.add(endToken);
              k += endToken.length;
              closed = true;
              break;
            }
            mask.add(text[k]);
            k++;
          }
          if (!closed) return false;
          if (mask.line > startLine) mask.markProtected(startLine, mask.line);
          i = k;
          continue;
        }
      }
    }
    if (c === '"') {
      const startLine = mask.line;
      mask.add('"');
      let j = i + 1;
      let closed = false;
      while (j < text.length) {
        const ch = text[j];
        if (ch === '\\') {
          mask.add(ch);
          j++;
          if (j < text.length) {
            mask.add(text[j]);
            j++;
          }
          continue;
        }
        if (ch === '"') {
          mask.add(ch);
          j++;
          closed = true;
          break;
        }
        mask.add(ch);
        j++;
      }
      if (!closed) return false;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      i = j;
      continue;
    }
    if (c === "'") {
      let j = i + 1;
      let closed = false;
      if (j < text.length) {
        if (text[j] === '\\') {
          let k = j;
          while (k < text.length && text[k] !== '\n') {
            if (text[k] === '\\') {
              k += 2;
              continue;
            }
            if (text[k] === "'") {
              closed = true;
              j = k + 1;
              break;
            }
            k++;
          }
        } else {
          const cp = text.codePointAt(j)!;
          const len = cp > 0xffff ? 2 : 1;
          if (text[j + len] === "'") {
            closed = true;
            j = j + len + 1;
          }
        }
      }
      if (closed) {
        mask.add(text.slice(i, j));
        i = j;
        continue;
      }
      mask.add("'");
      i++;
      continue;
    }
    mask.add(c);
    i++;
  }
  return true;
}

const JS_EXPR_KEYWORDS = new Set([
  'return', 'throw', 'case', 'delete', 'void', 'typeof', 'instanceof', 'in',
  'of', 'new', 'do', 'else', 'yield', 'await', 'default',
]);
const JS_CONTROL_KEYWORDS = new Set(['if', 'while', 'for', 'with', 'switch', 'catch']);

function scanRegex(text: string, start: number): number {
  let j = start + 1;
  let inClass = false;
  while (j < text.length) {
    const c = text[j];
    if (c === '\n' || c === '\r') return -1;
    if (c === '\\') {
      j += 2;
      continue;
    }
    if (inClass) {
      if (c === ']') inClass = false;
      j++;
      continue;
    }
    if (c === '[') {
      inClass = true;
      j++;
      continue;
    }
    if (c === '/') {
      j++;
      while (j < text.length && /[A-Za-z]/.test(text[j])) j++;
      return j;
    }
    j++;
  }
  return -1;
}

function scanJsQuoted(text: string, mask: Mask, start: number, quote: string): number {
  mask.add(quote);
  let i = start + 1;
  while (i < text.length) {
    const c = text[i];
    if (c === '\\') {
      mask.add(c);
      i++;
      if (i < text.length) {
        mask.add(text[i]);
        i++;
      }
      continue;
    }
    if (c === quote) {
      mask.add(c);
      return i + 1;
    }
    mask.add(c);
    i++;
  }
  return -1;
}

function scanTemplate(text: string, mask: Mask, start: number): number {
  let i = start;
  while (i < text.length) {
    const c = text[i];
    if (c === '\\') {
      mask.add(c);
      i++;
      if (i < text.length) {
        mask.add(text[i]);
        i++;
      }
      continue;
    }
    if (c === '`') {
      mask.add('`');
      return i + 1;
    }
    if (c === '$' && text[i + 1] === '{') {
      mask.add('${');
      i += 2;
      const closing = scanJsCode(text, mask, i, true);
      if (closing < 0) return -1;
      mask.add('}');
      i = closing + 1;
      continue;
    }
    mask.add(c);
    i++;
  }
  return -1;
}

function scanJsCode(text: string, mask: Mask, start: number, stopAtBrace: boolean): number {
  let i = start;
  let exprAllowed = true;
  let lastKeyword: string | null = null;
  let braceDepth = 0;
  const parens: boolean[] = [];
  while (i < text.length) {
    const c = text[i];
    if (c === '\n' || c === ' ' || c === '\t' || c === '\r' || c === '\f' || c === '\v') {
      mask.add(c);
      i++;
      continue;
    }
    if (c === '/' && text[i + 1] === '/') {
      mask.markCommented();
      mask.add(' ');
      i += 2;
      while (i < text.length && text[i] !== '\n') i++;
      continue;
    }
    if (c === '/' && text[i + 1] === '*') {
      mask.markCommented();
      mask.add(' ');
      i += 2;
      let closed = false;
      while (i < text.length) {
        if (text[i] === '\n') {
          mask.add('\n');
          i++;
          continue;
        }
        if (text[i] === '*' && text[i + 1] === '/') {
          i += 2;
          closed = true;
          break;
        }
        i++;
      }
      if (!closed) return -1;
      mask.markCommented();
      continue;
    }
    if (c === '/') {
      // A regex literal may contain `//` or `/*` inside a character class.
      // Recognising the regex keeps those characters in the code comparison.
      const canStartRegex = exprAllowed || text[i + 1] === '[' || text[i + 1] === '\\';
      if (canStartRegex) {
        const end = scanRegex(text, i);
        if (end > 0) {
          mask.add(text.slice(i, end));
          i = end;
          exprAllowed = false;
          lastKeyword = null;
          continue;
        }
      }
      mask.add('/');
      i++;
      exprAllowed = true;
      lastKeyword = null;
      continue;
    }
    if (c === '"' || c === "'") {
      const startLine = mask.line;
      const end = scanJsQuoted(text, mask, i, c);
      if (end < 0) return -1;
      i = end;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      exprAllowed = false;
      lastKeyword = null;
      continue;
    }
    if (c === '`') {
      const startLine = mask.line;
      mask.add('`');
      i++;
      const end = scanTemplate(text, mask, i);
      if (end < 0) return -1;
      i = end;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      exprAllowed = false;
      lastKeyword = null;
      continue;
    }
    if (isJsIdentStart(c)) {
      let j = i + 1;
      while (j < text.length && isJsIdentPart(text[j])) j++;
      const word = text.slice(i, j);
      mask.add(word);
      i = j;
      exprAllowed = JS_EXPR_KEYWORDS.has(word);
      lastKeyword = word;
      continue;
    }
    if (/[0-9]/.test(c) || (c === '.' && /[0-9]/.test(text[i + 1] ?? ''))) {
      let j = i + 1;
      while (j < text.length && /[A-Za-z0-9_.]/.test(text[j])) j++;
      mask.add(text.slice(i, j));
      i = j;
      exprAllowed = false;
      lastKeyword = null;
      continue;
    }
    if (c === '(') {
      parens.push(lastKeyword !== null && JS_CONTROL_KEYWORDS.has(lastKeyword));
      mask.add('(');
      i++;
      exprAllowed = true;
      lastKeyword = null;
      continue;
    }
    if (c === ')') {
      const control = parens.pop() ?? false;
      mask.add(')');
      i++;
      exprAllowed = control;
      lastKeyword = null;
      continue;
    }
    if (c === '[') {
      mask.add('[');
      i++;
      exprAllowed = true;
      lastKeyword = null;
      continue;
    }
    if (c === ']') {
      mask.add(']');
      i++;
      exprAllowed = false;
      lastKeyword = null;
      continue;
    }
    if (c === '{') {
      mask.add('{');
      i++;
      if (stopAtBrace) braceDepth++;
      exprAllowed = true;
      lastKeyword = null;
      continue;
    }
    if (c === '}') {
      if (stopAtBrace && braceDepth === 0) return i;
      mask.add('}');
      i++;
      if (stopAtBrace) braceDepth--;
      exprAllowed = true;
      lastKeyword = null;
      continue;
    }
    mask.add(c);
    i++;
    exprAllowed = c !== '.' && c !== '#';
    lastKeyword = null;
  }
  return stopAtBrace ? -1 : i;
}

function scanCss(text: string, mask: Mask): boolean {
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === '\n') {
      mask.add('\n');
      i++;
      continue;
    }
    if (c === '/' && text[i + 1] === '*') {
      mask.markCommented();
      mask.add(' ');
      i += 2;
      let closed = false;
      while (i < text.length) {
        if (text[i] === '\n') {
          mask.add('\n');
          i++;
          continue;
        }
        if (text[i] === '*' && text[i + 1] === '/') {
          i += 2;
          closed = true;
          break;
        }
        i++;
      }
      if (!closed) return false;
      mask.markCommented();
      continue;
    }
    if (c === '"' || c === "'") {
      const startLine = mask.line;
      const end = scanJsQuoted(text, mask, i, c);
      if (end < 0) return false;
      i = end;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      continue;
    }
    mask.add(c);
    i++;
  }
  return true;
}

function scanSvelte(text: string, mask: Mask): boolean {
  let i = 0;
  while (i < text.length) {
    if (text.startsWith('<!--', i)) {
      mask.markCommented();
      let j = i + 4;
      let closed = false;
      while (j < text.length) {
        if (text.startsWith('-->', j)) {
          j += 3;
          closed = true;
          break;
        }
        if (text[j] === '\n') mask.add('\n');
        j++;
      }
      if (!closed) return false;
      mask.markCommented();
      i = j;
      continue;
    }
    const tag = text.slice(i).match(/^<(script|style)(?=[\s>])/i);
    if (tag) {
      let j = i + 1;
      let quote: string | null = null;
      let tagEnd = -1;
      while (j < text.length) {
        const ch = text[j];
        if (quote !== null) {
          if (ch === quote) quote = null;
          j++;
          continue;
        }
        if (ch === '"' || ch === "'") {
          quote = ch;
          j++;
          continue;
        }
        if (ch === '>') {
          tagEnd = j;
          break;
        }
        j++;
      }
      if (tagEnd < 0) return false;
      mask.add(text.slice(i, tagEnd + 1));
      const name = tag[1].toLowerCase();
      const close = new RegExp(`</${name}\\s*>`, 'ig');
      close.lastIndex = tagEnd + 1;
      const match = close.exec(text);
      if (!match) return false;
      const inner = text.slice(tagEnd + 1, match.index);
      const ok = name === 'script' ? scanJsCode(inner, mask, 0, false) >= 0 : scanCss(inner, mask);
      if (!ok) return false;
      mask.add(match[0]);
      i = match.index + match[0].length;
      continue;
    }
    mask.add(text[i]);
    i++;
  }
  return true;
}

function scanShellParameter(text: string, mask: Mask, start: number): number {
  mask.add('${');
  let i = start + 2;
  let depth = 1;
  let quote: string | null = null;
  const startLine = mask.line;
  while (i < text.length) {
    const c = text[i];
    if (quote !== null) {
      if (quote === '"' && c === '\\') {
        mask.add(c);
        i++;
        if (i < text.length) {
          mask.add(text[i]);
          i++;
        }
        continue;
      }
      if (c === quote) quote = null;
      mask.add(c);
      i++;
      continue;
    }
    if (c === "'" || c === '"') {
      quote = c;
      mask.add(c);
      i++;
      continue;
    }
    if (c === '\\') {
      mask.add(c);
      i++;
      if (i < text.length) {
        mask.add(text[i]);
        i++;
      }
      continue;
    }
    if (c === '{') depth++;
    if (c === '}') {
      depth--;
      mask.add(c);
      i++;
      if (depth === 0) {
        if (mask.line > startLine) mask.markProtected(startLine, mask.line);
        return i;
      }
      continue;
    }
    mask.add(c);
    i++;
  }
  return -1;
}

function scanShellArithmetic(text: string, mask: Mask, start: number): number {
  const startLine = mask.line;
  mask.add('$((');
  let i = start + 3;
  let depth = 2;
  while (i < text.length) {
    const c = text[i];
    if (c === '(') depth++;
    if (c === ')') {
      depth--;
      mask.add(c);
      i++;
      if (depth === 0) {
        if (mask.line > startLine) mask.markProtected(startLine, mask.line);
        return i;
      }
      continue;
    }
    mask.add(c);
    i++;
  }
  return -1;
}

function scanShellBacktick(text: string, mask: Mask, start: number): number {
  const startLine = mask.line;
  mask.add('`');
  let i = start + 1;
  while (i < text.length) {
    const c = text[i];
    if (c === '\\') {
      mask.add(c);
      i++;
      if (i < text.length) {
        mask.add(text[i]);
        i++;
      }
      continue;
    }
    if (c === '`') {
      mask.add(c);
      i++;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      return i;
    }
    mask.add(c);
    i++;
  }
  return -1;
}

function scanShellDouble(text: string, mask: Mask, start: number): number {
  const startLine = mask.line;
  mask.add('"');
  let i = start + 1;
  while (i < text.length) {
    const c = text[i];
    if (c === '\\') {
      mask.add(c);
      i++;
      if (i < text.length) {
        mask.add(text[i]);
        i++;
      }
      continue;
    }
    if (c === '"') {
      mask.add(c);
      i++;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      return i;
    }
    if (c === '$' && text[i + 1] === '(') {
      if (text[i + 2] === '(') {
        const end = scanShellArithmetic(text, mask, i);
        if (end < 0) return -1;
        i = end;
        continue;
      }
      mask.add('$(');
      i += 2;
      const end = scanShellCode(text, mask, i, true);
      if (end < 0) return -1;
      mask.add(')');
      i = end + 1;
      continue;
    }
    if (c === '$' && text[i + 1] === '{') {
      const end = scanShellParameter(text, mask, i);
      if (end < 0) return -1;
      i = end;
      continue;
    }
    if (c === '`') {
      const end = scanShellBacktick(text, mask, i);
      if (end < 0) return -1;
      i = end;
      continue;
    }
    mask.add(c);
    i++;
  }
  return -1;
}

function scanShellCode(text: string, mask: Mask, start: number, stopAtParen: boolean): number {
  let i = start;
  let atWordStart = true;
  const pending: { delimiter: string; stripTabs: boolean }[] = [];
  while (i < text.length) {
    const c = text[i];
    if (stopAtParen && c === ')') return i;
    if (c === '\n') {
      mask.add('\n');
      i++;
      atWordStart = true;
      while (pending.length > 0) {
        const { delimiter, stripTabs } = pending[0];
        let closed = false;
        while (i < text.length) {
          const end = text.indexOf('\n', i);
          const raw = end < 0 ? text.slice(i) : text.slice(i, end);
          mask.add(raw);
          mask.markProtected(mask.line, mask.line);
          if (end >= 0) {
            mask.add('\n');
            i = end + 1;
          } else {
            i = text.length;
          }
          const compared = stripTabs ? raw.replace(/^\t+/, '') : raw;
          if (compared === delimiter) {
            closed = true;
            break;
          }
          if (end < 0) break;
        }
        if (!closed) return -1;
        pending.shift();
      }
      continue;
    }
    if (c === "'") {
      const startLine = mask.line;
      mask.add("'");
      i++;
      let closed = false;
      while (i < text.length) {
        const ch = text[i];
        mask.add(ch);
        i++;
        if (ch === "'") {
          closed = true;
          break;
        }
      }
      if (!closed) return -1;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      atWordStart = false;
      continue;
    }
    if (c === '"') {
      const end = scanShellDouble(text, mask, i);
      if (end < 0) return -1;
      i = end;
      atWordStart = false;
      continue;
    }
    if (c === '`') {
      const end = scanShellBacktick(text, mask, i);
      if (end < 0) return -1;
      i = end;
      atWordStart = false;
      continue;
    }
    if (c === '\\') {
      const startLine = mask.line;
      mask.add('\\');
      i++;
      if (i < text.length) {
        mask.add(text[i]);
        if (text[i] === '\n' && mask.line > startLine) mask.markProtected(startLine, mask.line);
        i++;
      }
      atWordStart = false;
      continue;
    }
    if (c === '$' && text[i + 1] === '(') {
      if (text[i + 2] === '(') {
        const end = scanShellArithmetic(text, mask, i);
        if (end < 0) return -1;
        i = end;
      } else {
        mask.add('$(');
        i += 2;
        const end = scanShellCode(text, mask, i, true);
        if (end < 0) return -1;
        mask.add(')');
        i = end + 1;
      }
      atWordStart = false;
      continue;
    }
    if (c === '$' && text[i + 1] === '{') {
      const end = scanShellParameter(text, mask, i);
      if (end < 0) return -1;
      i = end;
      atWordStart = false;
      continue;
    }
    if (c === '#') {
      if (atWordStart) {
        mask.markCommented();
        mask.add(' ');
        i++;
        while (i < text.length && text[i] !== '\n') i++;
        continue;
      }
      mask.add('#');
      i++;
      atWordStart = false;
      continue;
    }
    if (text.startsWith('<<<', i)) {
      mask.add('<<<');
      i += 3;
      atWordStart = true;
      continue;
    }
    if (c === '<' && text[i + 1] === '<') {
      mask.add('<<');
      i += 2;
      let stripTabs = false;
      if (text[i] === '-') {
        stripTabs = true;
        mask.add('-');
        i++;
      }
      while (i < text.length && (text[i] === ' ' || text[i] === '\t')) {
        mask.add(text[i]);
        i++;
      }
      let delimiter = '';
      let copied = '';
      while (i < text.length) {
        const ch = text[i];
        if ('\n \t;|&()<>'.includes(ch)) break;
        if (ch === "'" || ch === '"') {
          const q = ch;
          copied += ch;
          i++;
          while (i < text.length && text[i] !== q) {
            if (q === '"' && text[i] === '\\' && i + 1 < text.length) {
              copied += text[i];
              i++;
            }
            delimiter += text[i];
            copied += text[i];
            i++;
          }
          if (i < text.length) {
            copied += text[i];
            i++;
          }
          continue;
        }
        if (ch === '\\' && i + 1 < text.length) {
          copied += ch;
          i++;
          delimiter += text[i];
          copied += text[i];
          i++;
          continue;
        }
        delimiter += ch;
        copied += ch;
        i++;
      }
      mask.add(copied);
      if (delimiter.length === 0) return -1;
      pending.push({ delimiter, stripTabs });
      atWordStart = false;
      continue;
    }
    if (c === ' ' || c === '\t') {
      mask.add(c);
      i++;
      atWordStart = true;
      continue;
    }
    if (';|&()<>'.includes(c)) {
      mask.add(c);
      i++;
      atWordStart = true;
      continue;
    }
    mask.add(c);
    i++;
    atWordStart = false;
  }
  return stopAtParen ? -1 : i;
}

function scanShell(text: string, mask: Mask): boolean {
  let start = 0;
  if (text.startsWith('#!')) {
    while (start < text.length && text[start] !== '\n') {
      mask.add(text[start]);
      start++;
    }
  }
  return scanShellCode(text, mask, start, false) === text.length;
}

function scanToml(text: string, mask: Mask): boolean {
  let i = 0;
  while (i < text.length) {
    const c = text[i];
    if (c === '\n') {
      mask.add('\n');
      i++;
      continue;
    }
    if (c === '#') {
      mask.markCommented();
      mask.add(' ');
      i++;
      while (i < text.length && text[i] !== '\n') i++;
      continue;
    }
    if (text.startsWith('"""', i) || text.startsWith("'''", i)) {
      const delim = text.slice(i, i + 3);
      const startLine = mask.line;
      mask.add(delim);
      i += 3;
      let closed = false;
      while (i < text.length) {
        if (delim === '"""' && text[i] === '\\') {
          mask.add(text[i]);
          i++;
          if (i < text.length) {
            mask.add(text[i]);
            i++;
          }
          continue;
        }
        if (text.startsWith(delim, i)) {
          mask.add(delim);
          i += 3;
          closed = true;
          break;
        }
        mask.add(text[i]);
        i++;
      }
      if (!closed) return false;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      continue;
    }
    if (c === '"' || c === "'") {
      const quote = c;
      const startLine = mask.line;
      mask.add(c);
      i++;
      let closed = false;
      while (i < text.length) {
        if (quote === '"' && text[i] === '\\') {
          mask.add(text[i]);
          i++;
          if (i < text.length) {
            mask.add(text[i]);
            i++;
          }
          continue;
        }
        if (text[i] === quote) {
          mask.add(text[i]);
          i++;
          closed = true;
          break;
        }
        if (text[i] === '\n') return false;
        mask.add(text[i]);
        i++;
      }
      if (!closed) return false;
      if (mask.line > startLine) mask.markProtected(startLine, mask.line);
      continue;
    }
    mask.add(c);
    i++;
  }
  return true;
}

function scanYaml(text: string, mask: Mask): boolean {
  const lines = text.split('\n');
  let blockIndent: number | null = null;
  let inSingle = false;
  let inDouble = false;
  for (let idx = 0; idx < lines.length; idx++) {
    const line = lines[idx];
    const isLast = idx === lines.length - 1;
    if (blockIndent !== null) {
      if (line.trim() === '') {
        mask.markProtected(mask.line, mask.line);
        mask.add(line);
        if (!isLast) mask.add('\n');
        continue;
      }
      const indent = /^[ \t]*/.exec(line)![0].length;
      if (indent > blockIndent) {
        mask.markProtected(mask.line, mask.line);
        mask.add(line);
        if (!isLast) mask.add('\n');
        continue;
      }
      blockIndent = null;
    }
    let out = '';
    const quoteAtStart = inSingle || inDouble;
    let i = 0;
    let commented = false;
    while (i < line.length) {
      const c = line[i];
      if (inSingle) {
        if (c === "'") {
          if (line[i + 1] === "'") {
            out += "''";
            i += 2;
            continue;
          }
          inSingle = false;
        }
        out += c;
        i++;
        continue;
      }
      if (inDouble) {
        if (c === '\\') {
          out += c;
          i++;
          if (i < line.length) {
            out += line[i];
            i++;
          }
          continue;
        }
        if (c === '"') inDouble = false;
        out += c;
        i++;
        continue;
      }
      if (c === "'") {
        inSingle = true;
        out += c;
        i++;
        continue;
      }
      if (c === '"') {
        inDouble = true;
        out += c;
        i++;
        continue;
      }
      if (c === '#' && (i === 0 || line[i - 1] === ' ' || line[i - 1] === '\t')) {
        commented = true;
        out += ' ';
        break;
      }
      out += c;
      i++;
    }
    mask.add(out);
    if (commented) mask.markCommented();
    const quoted = quoteAtStart || inSingle || inDouble;
    if (quoted) mask.markProtected(mask.line, mask.line);
    if (!inSingle && !inDouble) {
      const code = out.replace(/[ \t]+$/, '');
      if (/(?:^|[:-]\s*)[|>][+-]?[0-9]?\s*$/.test(code)) {
        blockIndent = code.match(/^[ \t]*/)![0].length;
      }
    }
    if (!isLast) mask.add('\n');
  }
  return !(inSingle || inDouble);
}

function scanUnit(text: string, mask: Mask): boolean {
  const lines = text.split('\n');
  for (let idx = 0; idx < lines.length; idx++) {
    const line = lines[idx];
    const trimmed = line.trimStart();
    if (trimmed.startsWith('#') || trimmed.startsWith(';')) {
      mask.markCommented();
      mask.add(' ');
    } else {
      mask.add(line);
    }
    if (idx < lines.length - 1) mask.add('\n');
  }
  return true;
}

function scanCaddy(text: string, mask: Mask): boolean {
  let i = 0;
  let quote: string | null = null;
  let startLine = -1;
  while (i < text.length) {
    const c = text[i];
    if (c === '\n') {
      mask.add('\n');
      i++;
      continue;
    }
    if (quote !== null) {
      if (quote === '"' && c === '\\') {
        mask.add(c);
        i++;
        if (i < text.length) {
          mask.add(text[i]);
          i++;
        }
        continue;
      }
      if (c === quote) {
        quote = null;
        mask.add(c);
        i++;
        if (mask.line > startLine) mask.markProtected(startLine, mask.line);
        continue;
      }
      mask.add(c);
      i++;
      continue;
    }
    if (c === '"' || c === '`') {
      quote = c;
      startLine = mask.line;
      mask.add(c);
      i++;
      continue;
    }
    if (c === '#' && (i === 0 || text[i - 1] === ' ' || text[i - 1] === '\t' || text[i - 1] === '\n')) {
      mask.markCommented();
      mask.add(' ');
      i++;
      while (i < text.length && text[i] !== '\n') i++;
      continue;
    }
    mask.add(c);
    i++;
  }
  if (quote !== null && mask.line > startLine) mask.markProtected(startLine, mask.line);
  return quote === null;
}

function scanGitignore(text: string, mask: Mask): boolean {
  const lines = text.split('\n');
  for (let idx = 0; idx < lines.length; idx++) {
    const line = lines[idx];
    if (line.startsWith('#')) {
      mask.markCommented();
      mask.add(' ');
    } else {
      mask.add(line);
    }
    if (idx < lines.length - 1) mask.add('\n');
  }
  return true;
}

function familyOf(path: string): Family | null {
  const name = path.split('/').pop() ?? '';
  if (name === 'Caddyfile' || name.startsWith('Caddyfile-')) return 'caddy';
  if (name === '.gitignore') return 'gitignore';
  const dot = name.lastIndexOf('.');
  const ext = dot >= 0 ? name.slice(dot).toLowerCase() : '';
  switch (ext) {
    case '.rs':
      return 'rust';
    case '.ts':
    case '.tsx':
    case '.js':
    case '.mjs':
    case '.cjs':
    case '.jsonc':
      return 'js';
    case '.svelte':
      return 'svelte';
    case '.css':
      return 'css';
    case '.sh':
      return 'shell';
    case '.toml':
      return 'toml';
    case '.yml':
    case '.yaml':
      return 'yaml';
    case '.service':
    case '.timer':
    case '.path':
    case '.socket':
    case '.target':
    case '.mount':
    case '.conf':
      return 'unit';
    default:
      return null;
  }
}

export function isCommentOnlyFile(path: string, before: string, after: string): boolean {
  if (before.includes('\r') || after.includes('\r')) return false;
  const family = familyOf(path);
  if (family === null) return false;
  const oldMask = new Mask();
  const newMask = new Mask();
  const ok =
    family === 'rust' ? scanRust(before, oldMask) && scanRust(after, newMask)
    : family === 'js' ? scanJsCode(before, oldMask, 0, false) >= 0 && scanJsCode(after, newMask, 0, false) >= 0
    : family === 'svelte' ? scanSvelte(before, oldMask) && scanSvelte(after, newMask)
    : family === 'css' ? scanCss(before, oldMask) && scanCss(after, newMask)
    : family === 'shell' ? scanShell(before, oldMask) && scanShell(after, newMask)
    : family === 'toml' ? scanToml(before, oldMask) && scanToml(after, newMask)
    : family === 'yaml' ? scanYaml(before, oldMask) && scanYaml(after, newMask)
    : family === 'unit' ? scanUnit(before, oldMask) && scanUnit(after, newMask)
    : family === 'caddy' ? scanCaddy(before, oldMask) && scanCaddy(after, newMask)
    : scanGitignore(before, oldMask) && scanGitignore(after, newMask);
  if (!ok) return false;
  return sameLines(oldMask.normalized(), newMask.normalized());
}

function git(repo: string, args: string[]): { ok: boolean; text: string; bytes: Uint8Array } {
  const p = Bun.spawnSync(['git', '-C', repo, ...args], { stdout: 'pipe', stderr: 'pipe' });
  return { ok: p.exitCode === 0, text: new TextDecoder().decode(p.stdout), bytes: p.stdout };
}

function hasCommit(repo: string, rev: string): boolean {
  return git(repo, ['cat-file', '-e', `${rev}^{commit}`]).ok;
}

function revParse(repo: string, rev: string): string | null {
  const r = git(repo, ['rev-parse', '--verify', `${rev}^{commit}`]);
  return r.ok ? r.text.trim() : null;
}

function fetchCommit(repo: string, sha: string): void {
  git(repo, ['fetch', '--no-tags', '--depth=1', 'origin', sha]);
}

function ensureCommits(repo: string, base: string, head: string): boolean {
  if (hasCommit(repo, base) && hasCommit(repo, head)) return true;
  if (!hasCommit(repo, base) || !hasCommit(repo, head)) {
    git(repo, ['fetch', '--no-tags', '--depth=1', 'origin', base, head]);
  }
  if (!hasCommit(repo, base)) fetchCommit(repo, base);
  if (!hasCommit(repo, head)) fetchCommit(repo, head);
  if (hasCommit(repo, base) && hasCommit(repo, head)) return true;
  const prNumber = process.env.PR_NUMBER;
  const baseRef = process.env.BASE_REF;
  if (prNumber && baseRef) {
    if (!hasCommit(repo, head)) git(repo, ['fetch', '--no-tags', '--depth=1', 'origin', `refs/pull/${prNumber}/head`]);
    if (revParse(repo, 'FETCH_HEAD') !== head) return false;
    if (!hasCommit(repo, base)) git(repo, ['fetch', '--no-tags', '--depth=1', 'origin', `refs/heads/${baseRef}`]);
    if (revParse(repo, 'FETCH_HEAD') !== base) return false;
  }
  return hasCommit(repo, base) && hasCommit(repo, head);
}

function decodeBlob(repo: string, sha: string): string | null {
  const r = git(repo, ['cat-file', 'blob', sha]);
  if (!r.ok) return null;
  if (r.bytes.includes(0)) return null;
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(r.bytes);
  } catch {
    return null;
  }
}

export function classifyDiff(repo: string, base: string, head: string): { commentOnly: boolean; reasons: string[] } {
  if (base === head) return { commentOnly: false, reasons: ['base and head are the same commit'] };
  const diff = git(repo, ['diff', '--raw', '--no-renames', '--no-abbrev', base, head]);
  if (!diff.ok) return { commentOnly: false, reasons: ['git diff failed'] };
  const lines = diff.text.split('\n').filter(line => line.length > 0);
  if (lines.length === 0) return { commentOnly: false, reasons: ['no changes'] };
  let checked = 0;
  for (const line of lines) {
    const m = /^:(\d{6}) (\d{6}) ([0-9a-f]+) ([0-9a-f]+) ([A-Z])\t(.*)$/.exec(line);
    if (!m) return { commentOnly: false, reasons: [`unparseable diff line: ${line}`] };
    const [, oldMode, newMode, oldSha, newSha, status, path] = m;
    if (status !== 'M') return { commentOnly: false, reasons: [`${path}: status ${status}`] };
    if (oldMode !== newMode || (oldMode !== '100644' && oldMode !== '100755')) {
      return { commentOnly: false, reasons: [`${path}: file mode ${oldMode} -> ${newMode}`] };
    }
    if (oldSha === newSha) continue;
    const before = decodeBlob(repo, oldSha);
    const after = decodeBlob(repo, newSha);
    if (before === null || after === null) {
      return { commentOnly: false, reasons: [`${path}: binary, non-UTF-8, or unreadable blob`] };
    }
    checked++;
    if (!isCommentOnlyFile(path, before, after)) {
      return { commentOnly: false, reasons: [`${path}: non-comment or unsupported change`] };
    }
  }
  if (checked === 0) return { commentOnly: false, reasons: ['no changed content'] };
  return { commentOnly: true, reasons: [] };
}

if (import.meta.main) {
  try {
    const [base, head] = process.argv.slice(2);
    if (!base || !head) {
      console.log('false');
      process.exit(0);
    }
    const repo = process.cwd();
    if (!ensureCommits(repo, base, head)) {
      console.error('comment-only: base or head commit unavailable');
      console.log('false');
      process.exit(0);
    }
    const result = classifyDiff(repo, base, head);
    if (!result.commentOnly) console.error(`comment-only: no (${result.reasons.slice(0, 3).join('; ')})`);
    console.log(result.commentOnly ? 'true' : 'false');
  } catch (error) {
    console.error(`comment-only: ${error instanceof Error ? error.message : String(error)}`);
    console.log('false');
  }
}
