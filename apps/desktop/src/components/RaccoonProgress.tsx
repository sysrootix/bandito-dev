import { useEffect, useState, type CSSProperties } from "react";
import { Check, PawPrint, Sparkle } from "lucide-react";
import avatar from "../assets/bandito-avatar-silver.jpg";
import type { HarvestProgress, RepoStage } from "../lib/model";
import "./raccoon-progress.css";

const steps = ["Чтение чатов", "Скрытие паролей", "Сборка карточек"];
const captions = [
  ["Енот просматривает свежие чаты…", "Ищем разговоры о ваших проектах…"],
  ["Прячем ключи и пароли в сейф…", "Готовим очищенные фрагменты…"],
  [
    "Вытаскиваем проекты и договорённости…",
    "Раскладываем карточки по полочкам…",
  ],
];

function RaccoonScene({
  label,
  value,
  description,
}: {
  label: string;
  value?: number;
  description: string;
}) {
  return (
    <div
      className="raccoon-scene"
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value}
      aria-valuetext={description}
    >
      <div className="raccoon-track" aria-hidden="true">
        <span className="raccoon-fill" />
        <span className="raccoon-trail">
          {[12, 34, 56, 78, 96].map((position) => (
            <PawPrint
              key={position}
              size={10}
              style={{ left: position + "%" }}
            />
          ))}
        </span>
        <span className="raccoon-sparks">
          {[12, 40, 76].map((position, i) => (
            <Sparkle
              key={position}
              size={i === 1 ? 12 : 8}
              style={{ left: position + "%", animationDelay: i * -0.5 + "s" }}
            />
          ))}
        </span>
        <span className="raccoon-runner">
          <img src={avatar} alt="" />
        </span>
      </div>
    </div>
  );
}

const repoCaptions: Record<RepoStage, string> = {
  cloning: "Загружаем репозиторий с GitHub",
  pulling: "Получаем изменения с GitHub",
  importing: "Обновляем папки и заметки",
  pushing: "Отправляем правки в GitHub",
};

export function RaccoonProgress(
  props: { progress: HarvestProgress } | { repoStage: RepoStage },
) {
  if ("progress" in props)
    return <HarvestRaccoonProgress progress={props.progress} />;
  const label = repoCaptions[props.repoStage];
  return (
    <section
      className="raccoon-progress raccoon-repo"
      data-stage={props.repoStage}
    >
      <RaccoonScene label="Синхронизация репозитория" description={label} />
      <p className="raccoon-caption" role="status">
        {label}…
      </p>
    </section>
  );
}

function HarvestRaccoonProgress({ progress }: { progress: HarvestProgress }) {
  const { stage, processed, total, label } = progress;
  const step = stage === "reading" ? 0 : stage === "redacting" ? 1 : 2;
  const [caption, setCaption] = useState(0);
  useEffect(() => {
    setCaption(0);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const timer = window.setInterval(() => setCaption((n) => n + 1), 4800);
    return () => clearInterval(timer);
  }, [step]);
  const fraction = total ? Math.min(processed / total, 1) : 0;
  // Synthesis has no token-level completion signal. Keep the runner moving in
  // place there until the provider finishes, without inventing a percentage.
  const pct =
    stage === "done" ? 100 : [fraction * 60, 60 + fraction * 25, 89][step];
  const verb = stage === "redacting" ? "Обработано" : "Просмотрено";
  const noun = total % 10 === 1 && total % 100 !== 11 ? "чата" : "чатов";
  return (
    <section
      className="raccoon-progress"
      data-stage={stage}
      style={{ "--progress": pct + "%" } as CSSProperties}
    >
      <div className="raccoon-heading">
        <h3>Собираем память</h3>
        <span className="raccoon-count">
          {verb} {processed} из {total} {noun}
        </span>
      </div>
      <RaccoonScene
        label="Сбор памяти"
        value={stage === "synthesizing" ? undefined : Math.round(pct)}
        description={label + ". " + verb + " " + processed + " из " + total}
      />
      <p className="raccoon-caption">
        {stage === "done"
          ? "Всё готово к проверке"
          : captions[step][caption % 2]}
      </p>
      <ol className="raccoon-steps" aria-label="Этапы сбора памяти">
        {steps.map((name, i) => (
          <li
            key={name}
            aria-current={i === step ? "step" : undefined}
            data-complete={i < step || stage === "done"}
          >
            {i < step || stage === "done" ? (
              <Check size={11} />
            ) : (
              <span>{i + 1}.</span>
            )}
            {name}
          </li>
        ))}
      </ol>
      <p className="raccoon-detail" role="status">
        {label}
      </p>
    </section>
  );
}
