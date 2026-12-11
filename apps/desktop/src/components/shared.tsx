import {
  useLayoutEffect,
  type RefObject,
  useId,
  useRef,
  type KeyboardEventHandler,
  type ReactNode,
} from "react";
import {
  Mic,
  BookOpen,
  Inbox,
  Plane,
  Rocket,
  Layers3,
  ScanLine,
  Lightbulb,
  Compass,
  House,
  Folder,
  LockKeyhole,
  X,
  type LucideIcon,
} from "lucide-react";
import avatar from "../assets/bandito-avatar.png";
import type { Topic } from "../lib/model";

export function Mark({ size = 32 }: { size?: number }) {
  return (
    <img
      className="mascot-mark"
      src={avatar}
      alt=""
      width={size}
      height={size}
    />
  );
}
const symbols: Record<string, LucideIcon> = {
  "✦": Layers3,
  "🎙": Mic,
  "✈️": Plane,
  "🚀": Rocket,
  "🏠": House,
  layers: Layers3,
  scan: ScanLine,
  lightbulb: Lightbulb,
  compass: Compass,
  house: House,
  home: House,
  mic: Mic,
  inbox: Inbox,
  rocket: Rocket,
  book: BookOpen,
  folder: Folder,
};
export function TopicIcon({
  topic,
}: {
  topic: Pick<Topic, "icon" | "icon_bg" | "private_by_default">;
}) {
  const Icon =
    symbols[topic.icon] ?? (topic.private_by_default ? LockKeyhole : Folder);
  return (
    <span
      style={
        /^#[a-f\d]{6}$/i.test(topic.icon_bg)
          ? { backgroundColor: topic.icon_bg }
          : undefined
      }
      className={"topic-icon tone-" + topic.icon_bg.replace(/[^a-z]/gi, "")}
    >
      <Icon size={18} />
    </span>
  );
}
export function IconButton({
  label,
  children,
  onClick,
  disabled,
  active,
  "data-tour": tourTarget,
}: {
  label: string;
  children: ReactNode;
  onClick?: () => void;
  disabled?: boolean;
  active?: boolean;
  "data-tour"?: string;
}) {
  return (
    <button
      data-tour={tourTarget}
      type="button"
      className={"icon-button" + (active ? " active" : "")}
      title={label}
      aria-label={label}
      disabled={disabled}
      onClick={onClick}
    >
      {children}
    </button>
  );
}
export function Toggle({
  label,
  checked,
  onChange,
  disabled,
}: {
  label: string;
  checked: boolean;
  onChange: () => void;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-label={label}
      aria-checked={checked}
      disabled={disabled}
      className={"switch" + (checked ? " on" : "")}
      onClick={onChange}
    >
      <span />
    </button>
  );
}
export function Modal({
  title,
  close,
  initialFocus,
  onKeyDown,
  children,
}: {
  title: string;
  close: () => void;
  initialFocus?: RefObject<HTMLElement | null>;
  onKeyDown?: KeyboardEventHandler<HTMLDialogElement>;
  children: ReactNode;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const id = useId();
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    (initialFocus?.current ?? dialog).focus({ preventScroll: true });
    return () => {
      dialog.close();
    };
  }, [initialFocus]);
  return (
    <dialog
      ref={ref}
      className="modal"
      tabIndex={-1}
      aria-labelledby={id}
      onKeyDown={onKeyDown}
      onCancel={(event) => {
        event.preventDefault();
        close();
      }}
      onClick={(e) => {
        if (e.target === ref.current) {
          const r = ref.current.getBoundingClientRect();
          if (
            e.clientX < r.left ||
            e.clientX > r.right ||
            e.clientY < r.top ||
            e.clientY > r.bottom
          )
            close();
        }
      }}
    >
      <header>
        <h2 id={id}>{title}</h2>
        <IconButton label="Закрыть" onClick={close}>
          <X size={18} />
        </IconButton>
      </header>
      {children}
    </dialog>
  );
}
export function when(date: string) {
  const time = Date.parse(date);
  if (!Number.isFinite(time)) return "";
  const minutes = Math.max(0, Math.floor((Date.now() - time) / 60000));
  if (minutes < 1) return "Сейчас";
  if (minutes < 60) return minutes + " мин назад";
  if (minutes < 1440) return Math.floor(minutes / 60) + " ч назад";
  return new Date(time).toLocaleDateString("ru", {
    day: "numeric",
    month: "short",
  });
}
export function errorMessage(e: unknown) {
  return e instanceof Error
    ? e.message
    : typeof e === "string"
      ? e
      : "Не удалось выполнить действие. Попробуйте ещё раз.";
}
