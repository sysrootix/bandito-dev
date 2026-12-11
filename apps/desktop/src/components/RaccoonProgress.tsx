import { useEffect, useState, type CSSProperties } from "react";
import { Check, PawPrint, Sparkle } from "lucide-react";
import avatar from "../assets/bandito-avatar-silver.jpg";
import { useI18n } from "../lib/i18n";
import type { HarvestProgress, RepoStage } from "../lib/model";
import "./raccoon-progress.css";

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

const repoCaptions: Record<RepoStage, { ru: string; en: string }> = {
  cloning: {
    ru: "Загружаем репозиторий с GitHub",
    en: "Cloning repository from GitHub",
  },
  pulling: {
    ru: "Получаем изменения с GitHub",
    en: "Pulling changes from GitHub",
  },
  importing: {
    ru: "Обновляем папки и заметки",
    en: "Updating folders and notes",
  },
  pushing: {
    ru: "Отправляем правки в GitHub",
    en: "Pushing changes to GitHub",
  },
};

export function RaccoonProgress(
  props: { progress: HarvestProgress } | { repoStage: RepoStage },
) {
  const { tr } = useI18n();
  if ("progress" in props)
    return <HarvestRaccoonProgress progress={props.progress} />;
  const entry = repoCaptions[props.repoStage];
  const label = tr(entry.ru, entry.en);
  return (
    <section
      className="raccoon-progress raccoon-repo"
      data-stage={props.repoStage}
    >
      <RaccoonScene
        label={tr("Синхронизация репозитория", "Repository sync")}
        description={label}
      />
      <p className="raccoon-caption" role="status">
        {label}…
      </p>
    </section>
  );
}

function HarvestRaccoonProgress({ progress }: { progress: HarvestProgress }) {
  const { tr, locale } = useI18n();
  const { stage, processed, total, label } = progress;
  const step = stage === "reading" ? 0 : stage === "redacting" ? 1 : 2;
  const [caption, setCaption] = useState(0);
  useEffect(() => {
    setCaption(0);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const timer = window.setInterval(() => setCaption((n) => n + 1), 4800);
    return () => clearInterval(timer);
  }, [step]);
  const steps = [
    tr("Чтение чатов", "Reading chats"),
    tr("Скрытие паролей", "Redacting secrets"),
    tr("Сборка карточек", "Building cards"),
  ];
  const captions = [
    [
      tr("Енот просматривает свежие чаты…", "Scanning recent chats…"),
      tr(
        "Ищем разговоры о ваших проектах…",
        "Looking for conversations about your projects…",
      ),
    ],
    [
      tr("Прячем ключи и пароли в сейф…", "Redacting keys and passwords…"),
      tr("Готовим очищенные фрагменты…", "Preparing sanitized snippets…"),
    ],
    [
      tr(
        "Вытаскиваем проекты и договорённости…",
        "Extracting projects and decisions…",
      ),
      tr(
        "Раскладываем карточки по полочкам…",
        "Organizing cards into topics…",
      ),
    ],
  ];
  const fraction = total ? Math.min(processed / total, 1) : 0;
  // Synthesis has no token-level completion signal. Keep the runner moving in
  // place there until the provider finishes, without inventing a percentage.
  const pct =
    stage === "done" ? 100 : [fraction * 60, 60 + fraction * 25, 89][step];
  const countText =
    locale === "en"
      ? `${stage === "redacting" ? "Processed" : "Scanned"} ${processed} of ${total} ${total === 1 ? "chat" : "chats"}`
      : `${stage === "redacting" ? "Обработано" : "Просмотрено"} ${processed} из ${total} ${total % 10 === 1 && total % 100 !== 11 ? "чата" : "чатов"}`;
  const countShort =
    locale === "en"
      ? `${stage === "redacting" ? "Processed" : "Scanned"} ${processed} of ${total}`
      : `${stage === "redacting" ? "Обработано" : "Просмотрено"} ${processed} из ${total}`;
  return (
    <section
      className="raccoon-progress"
      data-stage={stage}
      style={{ "--progress": pct + "%" } as CSSProperties}
    >
      <div className="raccoon-heading">
        <h3>{tr("Собираем память", "Harvesting memory")}</h3>
        <span className="raccoon-count">{countText}</span>
      </div>
      <RaccoonScene
        label={tr("Сбор памяти", "Memory harvest")}
        value={stage === "synthesizing" ? undefined : Math.round(pct)}
        description={label + ". " + countShort}
      />
      <p className="raccoon-caption">
        {stage === "done"
          ? tr("Всё готово к проверке", "Ready for review")
          : captions[step][caption % 2]}
      </p>
      <ol
        className="raccoon-steps"
        aria-label={tr("Этапы сбора памяти", "Memory harvest stages")}
      >
        {steps.map((name, i) => (
          <li
            key={i}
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
