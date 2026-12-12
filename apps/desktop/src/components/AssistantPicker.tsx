import { useEffect, useId, useRef, useState } from "react";
import { Check, ChevronDown } from "lucide-react";
import { BrandIcon } from "./BrandIcons";
import { SelectDropdown } from "./SelectDropdown";
import "./assistant-picker.css";
import type { AiConnection, ChatProvider } from "../lib/model";

type Preferences = Pick<AiConnection, "model" | "reasoning_effort">;
interface Assistant {
  id: ChatProvider;
  name: string;
  available: boolean;
  connection?: AiConnection;
}

const models = {
  codex: ["gpt-6.2-sol", "gpt-6.2-astra", "gpt-5.4"],
  claude: ["sonnet", "opus", "haiku"],
  gemini: ["auto", "pro", "flash"],
  antigravity: ["auto", "gemini-3.1-pro", "gemini-3-flash"],
};

function ModelSettings({
  provider,
  save,
  busy,
}: {
  provider: Assistant;
  save: (settings: Preferences) => Promise<boolean>;
  busy: boolean;
}) {
  const suggestions = useId();
  const [model, setModel] = useState(provider.connection?.model ?? "");
  const [effort, setEffort] = useState<
    NonNullable<AiConnection["reasoning_effort"]> | ""
  >(provider.connection?.reasoning_effort ?? "");
  if (provider.id === "local") return null;
  const dirty =
    model.trim() !== (provider.connection?.model ?? "") ||
    effort !== (provider.connection?.reasoning_effort ?? "");
  return (
    <form
      className="assistant-settings"
      onSubmit={(event) => {
        event.preventDefault();
        void save({
          model: model.trim() || null,
          reasoning_effort: effort || null,
        });
      }}
    >
      <label>
        Модель
        <input
          list={suggestions}
          value={model}
          onChange={(event) => setModel(event.target.value)}
          disabled={busy}
          placeholder="По умолчанию"
          maxLength={160}
          autoComplete="off"
          spellCheck={false}
        />
        <datalist id={suggestions}>
          {models[provider.id].map((value) => (
            <option value={value} key={value} />
          ))}
        </datalist>
      </label>
      {provider.id === "codex" && (
        <label>
          Глубина рассуждения
          <SelectDropdown
            label="Глубина рассуждения"
            value={effort}
            disabled={busy}
            onChange={(val) => setEffort(val as typeof effort)}
            options={[
              { value: "", label: "По умолчанию" },
              { value: "low", label: "Низкая" },
              { value: "medium", label: "Средняя" },
              { value: "high", label: "Высокая" },
            ]}
          />
        </label>
      )}
      {dirty && (
        <button type="submit" className="pill" disabled={busy}>
          Применить
        </button>
      )}
    </form>
  );
}

export function AssistantPicker({
  providers,
  provider,
  choose,
  save,
  busy,
}: {
  providers: Assistant[];
  provider: Assistant;
  choose: (id: ChatProvider) => void;
  save: (settings: Preferences) => Promise<boolean>;
  busy: boolean;
}) {
  const [open, setOpen] = useState(false);
  const container = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const popupId = useId();
  useEffect(() => {
    if (!open) return;
    function outside(event: Event) {
      if (
        event.target instanceof Node &&
        !container.current?.contains(event.target)
      )
        setOpen(false);
    }
    document.addEventListener("pointerdown", outside);
    document.addEventListener("focusin", outside);
    return () => {
      document.removeEventListener("pointerdown", outside);
      document.removeEventListener("focusin", outside);
    };
  }, [open]);
  return (
    <div
      className="assistant-picker"
      ref={container}
      onKeyDown={(event) => {
        if (event.key === "Escape" && open) {
          event.stopPropagation();
          setOpen(false);
          trigger.current?.focus();
        }
      }}
    >
      <button
        type="button"
        ref={trigger}
        className="select-trigger ai-select"
        aria-label="Выбрать помощника"
        aria-expanded={open}
        aria-controls={open ? popupId : undefined}
        onClick={() => setOpen(!open)}
      >
        <BrandIcon id={provider.id} size={16} />
        <span>{provider.name}</span>
        <ChevronDown size={13} />
      </button>
      {open && (
        <section
          id={popupId}
          aria-label="Настройки помощника"
          className="assistant-popover"
        >
          {providers.map((p) => (
            <button
              type="button"
              key={p.id}
              className="assistant-choice"
              aria-pressed={provider.id === p.id}
              disabled={!p.available || busy}
              onClick={() => choose(p.id)}
            >
              <BrandIcon id={p.id} size={16} />
              <span>{p.name}</span>
              {provider.id === p.id && <Check size={14} />}
            </button>
          ))}
          <ModelSettings
            key={provider.id}
            provider={provider}
            busy={busy}
            save={save}
          />
        </section>
      )}
    </div>
  );
}
