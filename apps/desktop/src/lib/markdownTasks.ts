import { marked, Tokenizer, type Token, type Tokens } from "marked";

export interface TaskPosition {
  line: number;
  column: number;
}

// Marked hands the tokenizer the unconsumed suffix of the current block. Keep
// that position even when a preceding link definition produced no visible token.
class NoteTokenizer extends Tokenizer {
  remaining = new WeakMap<Token, number>();
  override list(source: string) {
    const token = super.list(source);
    if (!token) return;
    this.remaining.set(token, source.length);
    // Marked requires a space after the bracket. Imported notes can also
    // contain an empty task or a tab between the bracket and its label.
    for (const item of token.items) {
      if (item.task || !/^\[[ xX]\](?=\t|\n|$)/.test(item.text)) continue;
      item.task = true;
      item.checked = item.text[1] !== " ";
      item.text = item.text.slice(3).replace(/^[ \t]+/, "");
      this.lexer.state.top = false;
      item.tokens = this.lexer.blockTokens(item.text, []);
    }
    return token;
  }
  override blockquote(source: string) {
    const token = super.blockquote(source);
    if (token) this.remaining.set(token, source.length);
    return token;
  }
}

const lineBreaks = (text: string) => text.split("\n").length - 1;
const taskMarker = /^(?:[-+*]|\d+[.)])[\t ]+\[[ xX]\]/;

export function lexNote(markdown: string) {
  const source = markdown.replace(/\r\n|\r/g, "\n");
  const original = source.split("\n");
  const tokenizer = new NoteTokenizer();
  const tokens = marked.lexer(source, { ...marked.defaults, tokenizer });
  const positions = new WeakMap<Tokens.ListItem, TaskPosition>();
  function visit(text: string, blocks: Token[], firstLine: number) {
    let offset = 0;
    let line = firstLine;
    for (const block of blocks) {
      const remaining = tokenizer.remaining.get(block);
      if (remaining === undefined) continue;
      const token = block as Tokens.Blockquote | Tokens.List;
      const raw = token.raw.trimEnd();
      let start = text.length - remaining;
      // Marked may lex a multi-part quote in separate chunks.
      if (start < offset || !text.startsWith(raw, start))
        start = text.indexOf(raw, offset);
      if (start < 0) continue;
      line += lineBreaks(text.slice(offset, start));
      if (token.type === "blockquote") {
        visit(token.text, token.tokens, line);
      } else {
        let itemLine = line;
        for (const item of token.items) {
          if (item.task) {
            // raw retains the bullet, but enclosing quote/list prefixes have
            // been removed. Align its first line with the original line's end.
            const first = item.raw.split("\n", 1)[0].trimEnd().trimStart();
            const physical = original[itemLine]?.trimEnd();
            const marker = taskMarker.exec(first);
            if (physical && marker) {
              // Nested list indentation may expand tabs. Compare the remaining
              // label as well, since two nested markers can occupy one line.
              const tail = first
                .slice(marker[0].length)
                .replace(/[ \t]+/g, " ");
              const candidates = physical.matchAll(
                /(?:[-+*]|\d+[.)])[ \t]+\[[ xX]\]/g,
              );
              for (const match of candidates) {
                const end = match.index + match[0].length;
                if (physical.slice(end).replace(/[ \t]+/g, " ") === tail) {
                  positions.set(item, { line: itemLine, column: end - 2 });
                  break;
                }
              }
            }
          }
          visit(item.text, item.tokens, itemLine);
          itemLine += lineBreaks(item.raw);
        }
      }
      offset = start + raw.length;
      line += lineBreaks(raw);
    }
  }
  visit(source, tokens, 0);
  return { tokens, positions };
}

export function toggleMarkdownTask(
  body: string,
  line: number,
  checked: boolean,
  column: number,
) {
  // Keep every original separator, including mixed line endings in imported notes.
  const parts = body.split(/(\r\n|\r|\n)/);
  const index = line * 2;
  const text = parts[index];
  if (text && /^\[[ xX]\]$/.test(text.slice(column - 1, column + 2))) {
    parts[index] =
      text.slice(0, column) + (checked ? "x" : " ") + text.slice(column + 1);
  }
  return parts.join("");
}

export function appendMarkdownTask(body: string, text: string) {
  const eol = body.match(/\r\n|\r|\n/)?.[0] ?? "\n";
  const separator = body && !/[\r\n]$/.test(body) ? eol : "";
  return body + separator + "- [ ] " + text.trim() + eol;
}
