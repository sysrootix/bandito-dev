import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { Check, ChevronDown, Search } from "lucide-react";
import "./select-dropdown.css";

interface SelectOption {
  value: string;
  label: string;
  icon?: ReactNode;
  disabled?: boolean;
}

interface SelectDropdownProps {
  label: string;
  id?: string;
  value: string;
  options: SelectOption[];
  onChange: (value: string) => void;
  disabled?: boolean;
  className?: string;
  placeholder?: string;
  alwaysSearchable?: boolean;
}

export function SelectDropdown({
  label,
  id,
  value,
  options,
  onChange,
  disabled,
  className = "",
  placeholder = "Выберите из списка",
  alwaysSearchable = false,
}: SelectDropdownProps) {
  const listId = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const anchorRect = useRef<DOMRect | null>(null);
  const popup = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const [position, setPosition] = useState<CSSProperties | null>(null);
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [highlight, setHighlight] = useState<string | undefined>();
  const selected = options.find((option) => option.value === value);
  const searchable =
    alwaysSearchable ||
    options.filter((option) => option.value !== "").length > 6;
  const visible = options.filter((option) =>
    option.label
      .toLocaleLowerCase("ru")
      .includes(query.trim().toLocaleLowerCase("ru")),
  );
  const selectable = visible.filter((option) => !option.disabled);
  const active =
    selectable.find((option) => option.value === highlight) ?? selectable[0];
  const activeId = active && listId + "-" + visible.indexOf(active);

  function show() {
    const anchor = trigger.current?.getBoundingClientRect();
    if (!anchor || disabled) return;
    anchorRect.current = anchor;
    trigger.current?.focus({ preventScroll: true });
    const margin = 8;
    const gap = 6;
    const width = Math.min(
      Math.max(220, anchor.width),
      window.innerWidth - margin * 2,
    );
    const above = anchor.top - margin - gap;
    const below = window.innerHeight - anchor.bottom - margin - gap;
    const preferredHeight = Math.min(
      318,
      options.length * 35 + (searchable ? 45 : 0) + 10,
    );
    const upward = below < preferredHeight && above > below;
    setPosition({
      width,
      left: Math.max(
        margin,
        Math.min(anchor.left, window.innerWidth - margin - width),
      ),
      ...(upward
        ? { bottom: window.innerHeight - anchor.top + gap }
        : { top: anchor.bottom + gap }),
      maxHeight: Math.min(
        preferredHeight,
        Math.max(60, upward ? above : below),
      ),
      transformOrigin: upward ? "center bottom" : "center top",
    });
    setQuery("");
    setHighlight(value);
    setOpen(true);
  }

  function choose(option: SelectOption) {
    if (disabled || option.disabled) return;
    onChange(option.value);
    setOpen(false);
    trigger.current?.focus({ preventScroll: true });
  }

  useLayoutEffect(() => {
    if (open && searchable) search.current?.focus({ preventScroll: true });
  }, [open, searchable]);

  useEffect(() => {
    if (open && activeId)
      document.getElementById(activeId)?.scrollIntoView({ block: "nearest" });
  }, [activeId, open]);

  useEffect(() => {
    if (!open) return;
    if (disabled) {
      setOpen(false);
      return;
    }
    function dismissOutside(event: Event) {
      const target = event.target;
      if (
        target instanceof Node &&
        (popup.current?.contains(target) || trigger.current?.contains(target))
      )
        return;
      setOpen(false);
    }
    function onScroll(event: Event) {
      // Focusing a trigger that was just scrolled into view can deliver its
      // pending scroll event after the popup has already been positioned.
      const rect = trigger.current?.getBoundingClientRect();
      if (
        rect &&
        rect.top === anchorRect.current?.top &&
        rect.left === anchorRect.current?.left
      )
        return;
      dismissOutside(event);
    }
    document.addEventListener("pointerdown", dismissOutside, true);
    document.addEventListener("focusin", dismissOutside);
    document.addEventListener("scroll", onScroll, true);
    window.addEventListener("resize", dismissOutside);
    return () => {
      document.removeEventListener("pointerdown", dismissOutside, true);
      document.removeEventListener("focusin", dismissOutside);
      document.removeEventListener("scroll", onScroll, true);
      window.removeEventListener("resize", dismissOutside);
    };
  }, [open, disabled]);

  function navigate(event: KeyboardEvent) {
    if (!open) {
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        show();
      }
      return;
    }
    if (event.key === "Escape" || event.key === "Tab") {
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
      }
      trigger.current?.focus({ preventScroll: true });
      setOpen(false);
    } else if (
      event.key === "Enter" ||
      (event.key === " " && event.target !== search.current)
    ) {
      event.preventDefault();
      if (active && !event.nativeEvent.isComposing) choose(active);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (!active) return;
      const delta = event.key === "ArrowDown" ? 1 : -1;
      const next =
        (selectable.indexOf(active) + delta + selectable.length) %
        selectable.length;
      setHighlight(selectable[next].value);
    } else if (!searchable && (event.key === "Home" || event.key === "End")) {
      event.preventDefault();
      setHighlight(
        selectable[event.key === "Home" ? 0 : selectable.length - 1]?.value,
      );
    }
  }

  return (
    <>
      <button
        id={id}
        type="button"
        ref={trigger}
        role="combobox"
        aria-label={label}
        title={selected?.label}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={position ? listId : undefined}
        aria-activedescendant={open && !searchable ? activeId : undefined}
        disabled={disabled}
        className={"select-trigger " + className}
        onKeyDown={navigate}
        onClick={() => (open ? setOpen(false) : show())}
      >
        {selected?.icon}
        <span>{selected?.label ?? placeholder}</span>
        <ChevronDown className="select-chevron" size={13} aria-hidden="true" />
      </button>
      {position &&
        createPortal(
          <div
            ref={popup}
            style={position}
            className="select-popup"
            data-open={open}
            aria-hidden={!open}
            inert={!open}
            onKeyDown={navigate}
            onAnimationEnd={(event) => {
              if (event.target === event.currentTarget && !open)
                setPosition(null);
            }}
          >
            {searchable && (
              <div className="select-search">
                <Search size={14} aria-hidden="true" />
                <input
                  ref={search}
                  type="text"
                  role="combobox"
                  aria-label={"Поиск · " + label}
                  aria-autocomplete="list"
                  aria-controls={listId}
                  aria-expanded={open}
                  aria-activedescendant={open ? activeId : undefined}
                  placeholder="Поиск…"
                  value={query}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) => {
                    setQuery(event.target.value);
                    setHighlight(undefined);
                  }}
                />
              </div>
            )}
            <div
              id={listId}
              role="listbox"
              aria-label={label}
              className="select-list"
            >
              {visible.map((option, index) => (
                <div
                  key={option.value}
                  id={listId + "-" + index}
                  role="option"
                  title={option.label}
                  aria-selected={option.value === value}
                  aria-disabled={!!option.disabled}
                  className="select-option"
                  data-active={option === active}
                  onMouseMove={() => {
                    if (!option.disabled) setHighlight(option.value);
                  }}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => choose(option)}
                >
                  {option.icon}
                  <span>{option.label}</span>
                  {option.value === value && (
                    <Check
                      className="select-check"
                      size={14}
                      aria-hidden="true"
                    />
                  )}
                </div>
              ))}
            </div>
            {!visible.length && (
              <p role="status" className="select-empty">
                Ничего не найдено
              </p>
            )}
          </div>,
          trigger.current?.closest("dialog") ?? document.body,
        )}
    </>
  );
}
