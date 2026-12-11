import {
  createContext,
  Fragment,
  useContext,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  Check,
  ChevronRight,
  Copy,
  Info,
  Lightbulb,
  NotebookPen,
  TriangleAlert,
} from "lucide-react";
import { marked, type MarkedToken, type Token, type Tokens } from "marked";
import { lexNote, type TaskPosition } from "../lib/markdownTasks";
import { NoteAttachment } from "./NoteAttachment";
import "./markdown.css";

interface MarkdownProps {
  markdown: string;
  topicId?: string;
  onToggleCheckbox?: (
    lineIndex: number,
    nextChecked: boolean,
    markerColumn: number,
  ) => void;
}

const MarkdownContext = createContext<
  Pick<MarkdownProps, "topicId" | "onToggleCheckbox"> & {
    positions?: WeakMap<Tokens.ListItem, TaskPosition>;
  }
>({});

function AttachmentLink({ token }: { token: Tokens.Image | Tokens.Link }) {
  const { topicId } = useContext(MarkdownContext);
  const label = plainText(token.tokens).trim();
  let filename: string;
  try {
    filename = decodeURIComponent(token.href.slice("attachment:".length));
  } catch {
    return label;
  }
  if (!topicId || !filename || /^[.]|[/:\\\u0000-\u001f]/u.test(filename))
    return label;
  return (
    <NoteAttachment
      key={topicId + "/" + filename}
      topicId={topicId}
      filename={filename}
      label={label || filename}
      embed={token.type === "image"}
    />
  );
}

function TaskItem({ item }: { item: Tokens.ListItem }) {
  const { positions, onToggleCheckbox } = useContext(MarkdownContext);
  const position = positions?.get(item);
  return (
    <li className={"md-task" + (item.checked ? " checked" : "")}>
      <input
        type="checkbox"
        checked={Boolean(item.checked)}
        aria-label={plainText(item.tokens).trim() || "Пункт задачи"}
        disabled={!onToggleCheckbox || !position}
        onChange={(e) => {
          if (position)
            onToggleCheckbox?.(
              position.line,
              e.target.checked,
              position.column,
            );
        }}
      />
      {item.tokens.map((token, i) =>
        token.type === "list" ? (
          <Fragment key={i}>{renderToken(token as MarkedToken)}</Fragment>
        ) : (
          <div className="md-task-text" key={i}>
            {renderToken(token as MarkedToken)}
          </div>
        ),
      )}
    </li>
  );
}

const callouts = {
  info: { title: "Информация", Icon: Info },
  tip: { title: "Совет", Icon: Lightbulb },
  warning: { title: "Внимание", Icon: TriangleAlert },
  note: { title: "Примечание", Icon: NotebookPen },
};

const calloutMarker = /^\[!(info|tip|warning|note)\][ \t]*(?:\r?\n)?/i;

function tokenText(token: MarkedToken): string {
  switch (token.type) {
    case "list":
      return token.items.map(tokenText).join(" ");
    case "table":
      return [token.header, ...token.rows]
        .flat()
        .map((c) => plainText(c.tokens))
        .join(" ");
    case "blockquote":
      return plainText(token.tokens).replace(calloutMarker, "") + " ";
    case "heading":
    case "paragraph":
    case "list_item":
      return plainText(token.tokens) + " ";
    case "hr":
    case "space":
    case "br":
      return " ";
    case "html":
    case "def":
      return "";
    default:
      return "tokens" in token && token.tokens
        ? plainText(token.tokens)
        : token.text;
  }
}

function plainText(tokens: Token[]): string {
  return tokens.map((token) => tokenText(token as MarkedToken)).join("");
}

export function plainSnippet(markdown: string, maxLen = 140): string {
  if (maxLen <= 0 || !markdown) return "";
  const text = plainText(marked.lexer(markdown)).replace(/\s+/g, " ").trim();
  return text.length > maxLen
    ? text.slice(0, maxLen - 1).trimEnd() + "…"
    : text;
}

function safeLink(href: string): string | undefined {
  if (!/^https?:\/\//i.test(href) || /[\s\\]/u.test(href)) return;
  try {
    return new URL(href).href;
  } catch {
    return;
  }
}

function CodeBlock({ text, lang }: Tokens.Code) {
  const [status, setStatus] = useState<"idle" | "copied" | "failed">("idle");
  return (
    <div className="md-code">
      <div className="md-code-bar">
        <span>{lang?.split(/\s+/)[0] || "Код"}</span>
        <button
          type="button"
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(text);
              setStatus("copied");
            } catch {
              setStatus("failed");
            }
          }}
        >
          {status === "copied" ? <Check size={13} /> : <Copy size={13} />}
          <span aria-live="polite">
            {status === "copied"
              ? "Скопировано"
              : status === "failed"
                ? "Повторить копирование"
                : "Копировать"}
          </span>
        </button>
      </div>
      <pre>
        <code>{text}</code>
      </pre>
    </div>
  );
}

function renderQuote(token: Tokens.Blockquote) {
  const [first, ...rest] = token.tokens;
  const lead = first?.type === "paragraph" ? first.tokens?.[0] : undefined;
  const marker = lead?.type === "text" ? calloutMarker.exec(lead.text) : null;
  if (!marker || lead?.type !== "text" || first?.type !== "paragraph")
    return <blockquote>{renderTokens(token.tokens)}</blockquote>;

  const kind = marker[1].toLowerCase() as keyof typeof callouts;
  const { title, Icon } = callouts[kind];
  const remaining = lead.text.slice(marker[0].length);
  const inlines = first.tokens?.slice(1) ?? [];
  if (remaining)
    inlines.unshift({ type: "text", text: remaining, raw: remaining });
  return (
    <aside className={`md-callout md-callout-${kind}`}>
      <div className="md-callout-title">
        <Icon size={16} />
        {title}
      </div>
      {inlines.length > 0 && <p>{renderTokens(inlines)}</p>}
      {renderTokens(rest)}
    </aside>
  );
}

function renderCell(cell: Tokens.TableCell, index: number) {
  const Cell = cell.header ? "th" : "td";
  return (
    <Cell
      key={index}
      scope={cell.header ? "col" : undefined}
      style={{ textAlign: cell.align ?? undefined }}
    >
      {renderTokens(cell.tokens)}
    </Cell>
  );
}

const headingTags = ["h1", "h2", "h3", "h4", "h5", "h6"] as const;

function renderToken(token: MarkedToken): ReactNode {
  switch (token.type) {
    case "heading": {
      const Heading = headingTags[token.depth - 1];
      return <Heading>{renderTokens(token.tokens)}</Heading>;
    }
    case "paragraph":
      return <p>{renderTokens(token.tokens)}</p>;
    case "strong":
      return <strong>{renderTokens(token.tokens)}</strong>;
    case "em":
      return <em>{renderTokens(token.tokens)}</em>;
    case "del":
      return <del>{renderTokens(token.tokens)}</del>;
    case "codespan":
      return <code>{token.text}</code>;
    case "code":
      return <CodeBlock {...token} />;
    case "br":
      return <br />;
    case "hr":
      return <hr />;
    case "link": {
      if (token.href.startsWith("attachment:"))
        return <AttachmentLink token={token} />;
      const href = safeLink(token.href);
      const label = renderTokens(token.tokens);
      return href ? (
        <a
          href={href}
          title={token.title ?? undefined}
          target="_blank"
          rel="noopener noreferrer"
        >
          {label}
        </a>
      ) : (
        label
      );
    }
    case "image":
      if (token.href.startsWith("attachment:"))
        return <AttachmentLink token={token} />;
      return plainText(token.tokens);
    case "blockquote":
      return renderQuote(token);
    case "list": {
      const items = renderTokens(token.items);
      return token.ordered ? (
        <ol start={typeof token.start === "number" ? token.start : undefined}>
          {items}
        </ol>
      ) : (
        <ul>{items}</ul>
      );
    }
    case "list_item":
      return token.task ? (
        <TaskItem item={token} />
      ) : (
        <li>{renderTokens(token.tokens)}</li>
      );
    case "table":
      return (
        <div className="md-table-scroll">
          <table>
            <thead>
              <tr>{token.header.map(renderCell)}</tr>
            </thead>
            <tbody>
              {token.rows.map((row, i) => (
                <tr key={i}>{row.map(renderCell)}</tr>
              ))}
            </tbody>
          </table>
        </div>
      );
    case "text":
      return token.tokens ? renderTokens(token.tokens) : token.text;
    case "html":
    case "escape":
      return token.text;
    case "space":
    case "def":
      return null;
  }
}

function renderTokens(tokens: Token[]): ReactNode[] {
  return tokens.map((token, index) => (
    <Fragment key={index}>{renderToken(token as MarkedToken)}</Fragment>
  ));
}

function renderDocument(tokens: Token[]) {
  const blocks: ReactNode[] = [];
  for (let i = 0; i < tokens.length; i++) {
    const token = tokens[i] as MarkedToken;
    if (
      token.type === "heading" &&
      token.depth === 2 &&
      /^(транскрипт|transcript)$/i.test(plainText(token.tokens).trim())
    ) {
      let end = i + 1;
      while (
        end < tokens.length &&
        !(
          tokens[end].type === "heading" &&
          (tokens[end] as Tokens.Heading).depth === 2
        )
      )
        end++;
      blocks.push(
        <details key={i} className="md-transcript">
          <summary>
            <ChevronRight size={16} />
            Транскрипт встречи (нажмите, чтобы развернуть)
          </summary>
          <div>{renderTokens(tokens.slice(i + 1, end))}</div>
        </details>,
      );
      i = end - 1;
    } else {
      blocks.push(<Fragment key={i}>{renderToken(token)}</Fragment>);
    }
  }
  return blocks;
}

export function MarkdownView({
  markdown,
  topicId,
  onToggleCheckbox,
}: MarkdownProps) {
  const document = useMemo(() => {
    const { tokens, positions } = lexNote(markdown);
    return {
      blocks: renderDocument(tokens),
      positions,
    };
  }, [markdown]);
  return (
    <MarkdownContext.Provider
      value={{ topicId, onToggleCheckbox, positions: document.positions }}
    >
      <div className="markdown-view selectable-text">{document.blocks}</div>
    </MarkdownContext.Provider>
  );
}
