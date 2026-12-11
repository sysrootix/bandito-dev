import { Globe } from "lucide-react";
import { useI18n, type Locale } from "../lib/i18n";
import { SelectDropdown } from "./SelectDropdown";

export function LanguageSelector({
  variant = "card",
}: {
  variant?: "card" | "inline";
}) {
  const { locale, setLocale, t } = useI18n();

  const options = [
    {
      value: "ru",
      label: t("settings.language.ru"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
    {
      value: "en",
      label: t("settings.language.en"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
    {
      value: "es",
      label: t("settings.language.es"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
    {
      value: "de",
      label: t("settings.language.de"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
    {
      value: "fr",
      label: t("settings.language.fr"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
    {
      value: "zh",
      label: t("settings.language.zh"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
    {
      value: "ja",
      label: t("settings.language.ja"),
      icon: <Globe size={14} aria-hidden="true" />,
    },
  ];

  const control = (
    <div className="settings-option">
      <div>
        <strong>{t("settings.language.label")}</strong>
        <small>{t("settings.language.description")}</small>
      </div>
      <SelectDropdown
        label={t("settings.language.label")}
        value={locale}
        options={options}
        onChange={(value) => setLocale(value as Locale)}
      />
    </div>
  );

  if (variant === "inline") return control;

  return (
    <section
      className="settings-card"
      aria-label={t("settings.language.title")}
    >
      <h3>{t("settings.language.title")}</h3>
      {control}
    </section>
  );
}
