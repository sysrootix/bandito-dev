import { useLayoutEffect, useRef, useState, type RefObject } from "react";
import {
  ArrowLeft,
  ArrowRight,
  Calendar,
  Check,
  KeyRound,
  Mail,
  Sparkles,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import { BrandIcon } from "./BrandIcons";
import relief from "../assets/memory-relief.png";
import "./guide.css";

const storageKey = "bandito_tour_done_v2";

export function showWelcome() {
  try {
    return localStorage.getItem(storageKey) !== "1";
  } catch {
    return true;
  }
}

type Section = "links" | "memory" | "protection";
type Step = { title: string; text: string; view: Section; target?: string };
const steps: Step[] = [
  {
    title: `Добро пожаловать в ${APP_NAME}!`,
    text: "Ваша единая память для AI-агентов, заметок, почты, календаря и паролей. Вот с чего лучше начать:",
    view: "memory",
  },
  {
    title: "Подключите AI-агентов (MCP) и источники",
    text: "Подключите Claude, Codex, Gemini или Cursor к общей памяти по MCP. Здесь же можно связать Gmail, Календарь, GitHub, Granola и Заметки Apple.",
    view: "links",
    target: "discovered-tools",
  },
  {
    title: "Организуйте память по темам",
    text: "Разделяйте проекты, работу и личное. Приватные темы с замочком скрыты от AI-агентов автоматически, а пароли защищены Touch ID.",
    view: "links",
    target: "add-topic",
  },
  {
    title: "Спрашивайте память и включайте автосбор",
    text: `Задавайте вопросы по заметкам, письмам и встречам, диктуйте голосом или запустите сбор памяти с Mac — ${APP_NAME} сам разложит важное по темам.`,
    view: "memory",
    target: "memory-composer",
  },
  {
    title: "Настройте облако и личные копии",
    text: "Сохраняйте зашифрованную копию в Bandito Cloud и при желании дублируйте заметки в свой приватный GitHub или на собственный VPS.",
    view: "protection",
    target: "cloud-sync-card",
  },
];

const quickStartChecklist: {
  step: number;
  title: string;
  detail: string;
  section: Section;
}[] = [
  {
    step: 1,
    title: "Подключите AI-агента через MCP",
    detail: "Claude, Codex или Gemini получат доступ к вашим открытым темам.",
    section: "links",
  },
  {
    step: 2,
    title: "Соберите память, почту и календарь",
    detail: "Импортируйте чаты, заметки, Gmail и расписание встреч с этого Mac.",
    section: "memory",
  },
  {
    step: 3,
    title: "Проверьте копии и автосбор",
    detail: "Включите синхронизацию в облаке, GitHub/VPS и фоновый автосбор.",
    section: "protection",
  },
];

const heroPills = [
  [
    <>
      <BrandIcon id="claude" size={13} />
      <BrandIcon id="codex" size={13} />
      <BrandIcon id="gemini" size={13} />
    </>,
    "AI-агенты + MCP",
  ],
  [
    <>
      <Mail size={13} />
      <Calendar size={13} />
    </>,
    "Почта и Календарь",
  ],
  [<KeyRound size={13} />, "Пароли + Touch ID"],
  [<Sparkles size={13} />, "Автосбор памяти"],
] as const;

const clamp = (value: number, low: number, high: number) =>
  Math.max(low, Math.min(value, high));

function visibleBox(element: HTMLElement) {
  let { left, top, right, bottom } = element.getBoundingClientRect();
  for (
    let parent = element.parentElement;
    parent;
    parent = parent.parentElement
  ) {
    const style = getComputedStyle(parent);
    if (style.overflowX === "visible" && style.overflowY === "visible")
      continue;
    const bounds = parent.getBoundingClientRect();
    if (style.overflowX !== "visible") {
      left = Math.max(left, bounds.left);
      right = Math.min(right, bounds.right);
    }
    if (style.overflowY !== "visible") {
      top = Math.max(top, bounds.top);
      bottom = Math.min(bottom, bounds.bottom);
    }
  }
  if (right <= left || bottom <= top) return null;
  left = clamp(left - 5, 2, window.innerWidth - 2);
  top = clamp(top - 5, 2, window.innerHeight - 2);
  right = clamp(right + 5, 2, window.innerWidth - 2);
  bottom = clamp(bottom + 5, 2, window.innerHeight - 2);
  if (right <= left || bottom <= top) return null;
  return {
    left,
    top,
    right,
    bottom,
    width: right - left,
    height: bottom - top,
  };
}

function positionGuide(element: HTMLElement, card: HTMLElement) {
  const box = visibleBox(element);
  if (!box) return null;
  const margin = 12;
  const gap = 32;
  const { width, height } = card.getBoundingClientRect();
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  const cx = (box.left + box.right) / 2;
  const cy = (box.top + box.bottom) / 2;
  // Prefer a fully visible card. For a very large target, use the edge with
  // the smallest overlap and let the arrow point into its visible portion.
  const candidates = [
    {
      side: "below",
      room: vh - box.bottom - height,
      left: cx - width / 2,
      top: box.bottom + gap,
    },
    {
      side: "above",
      room: box.top - height,
      left: cx - width / 2,
      top: box.top - height - gap,
    },
    {
      side: "right",
      room: vw - box.right - width,
      left: box.right + gap,
      top: cy - height / 2,
    },
    {
      side: "left",
      room: box.left - width,
      left: box.left - width - gap,
      top: cy - height / 2,
    },
  ];
  const best =
    candidates.find((c) => c.room >= margin + gap) ??
    // When a list fills a narrow screen, leave its heading and first action exposed.
    (box.height > vh / 2
      ? { side: "below", left: cx - width / 2, top: vh - height - margin }
      : candidates.reduce((a, b) => (a.room >= b.room ? a : b)));
  const left = clamp(best.left, margin, vw - width - margin);
  const top = clamp(best.top, margin, vh - height - margin);
  const arrowX = clamp(cx, left + 18, left + width - 18);
  const arrowY = clamp(cy, top + 18, top + height - 18);
  const arrow = {
    below: { x: arrowX, y: top - 16, angle: -90 },
    above: { x: arrowX, y: top + height + 16, angle: 90 },
    right: { x: left - 16, y: arrowY, angle: 180 },
    left: { x: left + width + 16, y: arrowY, angle: 0 },
  }[best.side]!;
  arrow.x = clamp(arrow.x, 15, vw - 15);
  arrow.y = clamp(arrow.y, 15, vh - 15);
  return { box, left, top, width, height, arrow };
}

function useSpotlight(
  target: string | undefined,
  card: RefObject<HTMLDivElement | null>,
) {
  const [measured, setMeasured] = useState<{
    target: string;
    placement: ReturnType<typeof positionGuide>;
  } | null>(null);
  useLayoutEffect(() => {
    if (!target || !card.current) return;
    const targetName = target;
    let frame = 0;
    let current: HTMLElement | null = null;
    const panel = card.current;
    function measure() {
      const next = document.querySelector<HTMLElement>(
        `[data-tour="${target}"]`,
      );
      if (next !== current) {
        if (current) observer.unobserve(current);
        current = next;
        if (current) {
          current.scrollIntoView({
            block: "nearest",
            inline: "nearest",
            behavior: "instant",
          });
          observer.observe(current);
        }
      }
      setMeasured({
        target: targetName,
        placement: current ? positionGuide(current, panel) : null,
      });
    }
    function schedule() {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(measure);
    }
    const observer = new ResizeObserver(schedule);
    observer.observe(panel);
    const mutations = new MutationObserver(schedule);
    const workspace = document.querySelector(".shell");
    if (workspace)
      mutations.observe(workspace, {
        childList: true,
        subtree: true,
        attributeFilter: ["class", "data-tour"],
      });
    window.addEventListener("resize", schedule);
    window.addEventListener("scroll", schedule, true);
    window.addEventListener("transitionend", schedule, true);
    measure();
    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      mutations.disconnect();
      window.removeEventListener("resize", schedule);
      window.removeEventListener("scroll", schedule, true);
      window.removeEventListener("transitionend", schedule, true);
    };
  }, [target, card]);
  return measured?.target === target ? (measured?.placement ?? null) : null;
}

type Placement = NonNullable<ReturnType<typeof positionGuide>>;

// A small, bounded overshoot gives the spotlight a spring finish even when
// the next control or the card sits directly against the edge of the window.
function springTravel(
  el: Element,
  from: Record<string, number>,
  to: Record<string, number>,
  bound: (key: string, value: number) => number,
) {
  const at = (progress: number) =>
    Object.fromEntries(
      Object.keys(to).map((key) => [
        key,
        bound(key, from[key] + (to[key] - from[key]) * progress) + "px",
      ]),
    );
  return el.animate(
    [
      { ...at(0), easing: "cubic-bezier(.19,.75,.28,1)" },
      { ...at(1.018), offset: 0.76, easing: "ease-out" },
      at(1),
    ],
    { duration: 440 },
  );
}

function useStepMotion(
  target: string | undefined,
  placement: Placement | null,
  panel: RefObject<HTMLDivElement | null>,
  ring: RefObject<HTMLDivElement | null>,
  pointer: RefObject<HTMLSpanElement | null>,
) {
  const previous = useRef<{ target: string; placement: Placement } | null>(
    null,
  );
  const running = useRef<Animation[]>([]);
  useLayoutEffect(() => {
    if (!target) {
      previous.current = null;
      running.current.forEach((animation) => animation.cancel());
      return;
    }
    if (!placement || !panel.current || !ring.current || !pointer.current)
      return;
    const last = previous.current;
    previous.current = { target, placement };
    if (!last) return;
    const p = last.placement;
    if (
      last.target === target &&
      p.left === placement.left &&
      p.top === placement.top &&
      p.box.left === placement.box.left &&
      p.box.top === placement.box.top &&
      p.box.width === placement.box.width &&
      p.box.height === placement.box.height
    )
      return;
    running.current.forEach((animation) => animation.cancel());
    if (
      last.target === target ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches
    )
      return;
    const vw = window.innerWidth,
      vh = window.innerHeight;
    const rect = (box: Placement["box"]) => ({
      left: box.left,
      top: box.top,
      width: box.width,
      height: box.height,
    });
    running.current = [
      springTravel(
        ring.current,
        rect(p.box),
        rect(placement.box),
        (key, value) =>
          clamp(value, 2, (key === "left" || key === "width" ? vw : vh) - 2),
      ),
      springTravel(
        panel.current,
        { left: p.left, top: p.top },
        { left: placement.left, top: placement.top },
        (key, value) =>
          clamp(
            value,
            12,
            (key === "left" ? vw - placement.width : vh - placement.height) -
              12,
          ),
      ),
      springTravel(
        pointer.current,
        { left: p.arrow.x, top: p.arrow.y },
        { left: placement.arrow.x, top: placement.arrow.y },
        (key, value) => clamp(value, 15, (key === "left" ? vw : vh) - 15),
      ),
    ];
  }, [target, placement, panel, ring, pointer]);
  useLayoutEffect(
    () => () => running.current.forEach((animation) => animation.cancel()),
    [],
  );
}

export function Guide({
  ready,
  close,
  navigate,
}: {
  ready: boolean;
  close: () => void;
  navigate: (view: Section, showTopics?: boolean) => void;
}) {
  const [index, setIndex] = useState(0);
  const step = steps[index];
  const dialog = useRef<HTMLDialogElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const ring = useRef<HTMLDivElement>(null);
  const pointer = useRef<HTMLSpanElement>(null);
  const placement = useSpotlight(step.target, panel);
  useStepMotion(step.target, placement, panel, ring, pointer);
  const welcome = index === 0;
  const last = index === steps.length - 1;

  useLayoutEffect(() => {
    const el = dialog.current!;
    el.showModal();
    return () => el.close();
  }, []);
  useLayoutEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, [index]);

  function go(next: number) {
    if (!ready || next < 0 || next >= steps.length || next === index) return;
    navigate(steps[next].view, steps[next].target === "add-topic");
    setIndex(next);
  }
  function finish() {
    try {
      localStorage.setItem(storageKey, "1");
    } catch {
      // Closing the tour also works in a WebView with disabled storage.
    }
    navigate("memory");
    close();
  }
  return (
    <dialog
      ref={dialog}
      className="tour-dialog"
      aria-labelledby="tour-title"
      aria-describedby="tour-description"
      onCancel={(event) => {
        event.preventDefault();
        finish();
      }}
      onKeyDown={(event) => {
        if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
          event.preventDefault();
          go(index + (event.key === "ArrowRight" ? 1 : -1));
        }
      }}
    >
      {placement && !welcome ? (
        <>
          <div
            ref={ring}
            className="tour-spotlight"
            aria-hidden="true"
            style={{
              left: placement.box.left,
              top: placement.box.top,
              width: placement.box.width,
              height: placement.box.height,
            }}
          />
          <span
            ref={pointer}
            className="tour-pointer"
            aria-hidden="true"
            style={{
              left: placement.arrow.x,
              top: placement.arrow.y,
              transform: `translate(-50%, -50%) rotate(${placement.arrow.angle}deg)`,
            }}
          >
            <ArrowRight size={24} strokeWidth={2.5} />
          </span>
        </>
      ) : (
        <div className="tour-scrim" aria-hidden="true" />
      )}
      <div
        className={`tour-panel${welcome ? " tour-welcome" : ""}`}
        ref={panel}
        style={
          placement && !welcome
            ? { left: placement.left, top: placement.top }
            : undefined
        }
        data-centered={!placement || welcome || undefined}
      >
        {welcome && (
          <div className="tour-hero">
            <img src={relief} alt="" />
            <div className="tour-pills">
              {heroPills.map(([icon, label]) => (
                <span className="tour-pill" key={label}>
                  <i aria-hidden="true">{icon}</i>
                  {label}
                </span>
              ))}
            </div>
          </div>
        )}
        <div className="tour-content">
          <div className="tour-meta">
            <div
              className="tour-progress"
              aria-label={`Шаг ${index + 1} из ${steps.length}`}
            >
              <span>
                {index + 1}/{steps.length}
              </span>
              <div className="tour-dots" aria-hidden="true">
                {steps.map((s, i) => (
                  <i
                    key={s.title}
                    className={
                      i === index ? "current" : i < index ? "past" : ""
                    }
                  />
                ))}
              </div>
            </div>
            <button className="tour-skip" onClick={finish}>
              Пропустить
            </button>
          </div>
          <div className="tour-copy" key={index}>
            <h2 id="tour-title" ref={heading} tabIndex={-1}>
              {step.title}
            </h2>
            <p id="tour-description">{step.text}</p>
            {welcome && (
              <div className="tour-checklist" aria-label="С чего начать">
                <span className="tour-checklist-label">С чего начать</span>
                <ol>
                  {quickStartChecklist.map((item) => (
                    <li key={item.step}>
                      <span className="tour-check-num" aria-hidden="true">
                        {item.step}
                      </span>
                      <div className="tour-check-copy">
                        <strong>{item.title}</strong>
                        <small>{item.detail}</small>
                      </div>
                    </li>
                  ))}
                </ol>
              </div>
            )}
          </div>
          <div className="tour-actions">
            {!welcome && (
              <button className="tour-back" onClick={() => go(index - 1)}>
                <ArrowLeft size={15} /> Назад
              </button>
            )}
            <button
              className="tour-next"
              disabled={!ready}
              onClick={() => (last ? finish() : go(index + 1))}
            >
              {welcome
                ? "Показать, как всё устроено"
                : last
                  ? "Начать работу"
                  : "Дальше"}
              {last ? <Check size={16} /> : <ArrowRight size={16} />}
            </button>
          </div>
        </div>
      </div>
    </dialog>
  );
}
