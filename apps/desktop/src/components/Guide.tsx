import { useState } from "react";
import {
  ArrowLeft,
  ArrowRight,
  AudioLines,
  Check,
  Cloud,
  Fingerprint,
  KeyRound,
  Laptop,
  LockKeyhole,
  Mic,
  Smartphone,
  Workflow,
} from "lucide-react";
import { APP_NAME } from "../config/brand";
import relief from "../assets/memory-relief.png";
import { Modal } from "./shared";

const key = "bandito_guide_seen_v1";
export function showWelcome() {
  try {
    return localStorage.getItem(key) !== "1";
  } catch {
    return true;
  }
}

const steps = [
  {
    title: `Как устроен ${APP_NAME}`,
    text: "Одна личная память для ваших нейросетей и приложений. Заметки, задачи и итоги встреч живут на вашем компьютере и собраны по темам.",
  },
  {
    title: "Подключите нейросети и Granola в 1 клик",
    text: "Откройте «Связи», выберите найденное приложение и укажите, какие темы ему доступны. Из Granola можно сразу забрать итоги и задачи встреч.",
  },
  {
    title: "Аккаунт и синхронизация везде",
    text: "Войдите в один аккаунт на MacBook, Windows и iPhone. Для дополнительной копии можно подключить личный GitHub или свой сервер.",
  },
  {
    title: "Приватность и пароли",
    text: "Личная тема скрыта от облачных нейросетей. Пароли хранятся в зашифрованном виде на вашем устройстве. Для записи секретов можно включить Touch ID.",
  },
];
function Illustration({ step }: { step: number }) {
  const groups = [
    [],
    [
      { Icon: AudioLines, label: "Claude" },
      { Icon: Workflow, label: "Связи" },
      { Icon: Mic, label: "Granola" },
    ],
    [
      { Icon: Laptop, label: "Mac · Windows" },
      { Icon: Cloud, label: APP_NAME },
      { Icon: Smartphone, label: "iPhone" },
    ],
    [
      { Icon: LockKeyhole, label: "Личное" },
      { Icon: Fingerprint, label: "Touch ID" },
      { Icon: KeyRound, label: "Пароли" },
    ],
  ];
  return (
    <div className={"guide-scene scene-" + step} aria-hidden="true">
      {step === 0 ? (
        <img src={relief} alt="" />
      ) : (
        groups[step].map(({ Icon, label }) => (
          <div className="guide-node" key={label}>
            <span>
              <Icon strokeWidth={1.4} />
            </span>
            <small>{label}</small>
          </div>
        ))
      )}
    </div>
  );
}

export function Guide({
  close,
  navigate,
}: {
  close: () => void;
  navigate: (view: "links" | "protection") => void;
}) {
  const [step, setStep] = useState(0);
  const [skip, setSkip] = useState(() => {
    try {
      return localStorage.getItem(key) !== "0";
    } catch {
      return true;
    }
  });
  function finish() {
    try {
      localStorage.setItem(key, skip ? "1" : "0");
    } catch {
      /* Storage may be unavailable in private windows. */
    }
    close();
  }
  const open = (view: "links" | "protection") => {
    finish();
    navigate(view);
  };
  return (
    <Modal
      title={`Гид по ${APP_NAME}`}
      close={finish}
      onKeyDown={(e) => {
        if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
          e.preventDefault();
          setStep((n) =>
            Math.max(
              0,
              Math.min(steps.length - 1, n + (e.key === "ArrowRight" ? 1 : -1)),
            ),
          );
        }
      }}
    >
      <div className="guide">
        <div className="guide-step" key={step} aria-live="polite">
          <Illustration step={step} />
          <h3>{steps[step].title}</h3>
          <p>{steps[step].text}</p>
          {step === 1 && (
            <button className="guide-shortcut" onClick={() => open("links")}>
              Открыть «Связи» <ArrowRight size={14} />
            </button>
          )}
          {step === 2 && (
            <button
              className="guide-shortcut"
              onClick={() => open("protection")}
            >
              Настроить в «Защите» <ArrowRight size={14} />
            </button>
          )}
        </div>
        <div className="guide-nav">
          <div className="guide-dots" aria-label="Шаги гида">
            {steps.map(({ title }, i) => (
              <button
                key={title}
                aria-current={step === i ? "step" : undefined}
                aria-label={`Шаг ${i + 1}. ${title}`}
                onClick={() => setStep(i)}
              />
            ))}
          </div>
          <button
            className="icon-button"
            aria-label="Предыдущий шаг"
            disabled={!step}
            onClick={() => setStep(step - 1)}
          >
            <ArrowLeft size={16} />
          </button>
          <button
            autoFocus
            className="guide-next"
            onClick={() => (step < 3 ? setStep(step + 1) : finish())}
          >
            {step < 3 ? (
              <>
                Дальше <ArrowRight size={14} />
              </>
            ) : (
              <>
                Готово <Check size={14} />
              </>
            )}
          </button>
        </div>
        <label className="guide-skip">
          <input
            type="checkbox"
            checked={skip}
            onChange={(e) => setSkip(e.target.checked)}
          />
          Больше не показывать при запуске
        </label>
      </div>
    </Modal>
  );
}
