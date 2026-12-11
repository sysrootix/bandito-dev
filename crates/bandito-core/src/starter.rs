use crate::model::{AiConnection, AppSource, DeviceNode, Topic, VaultSettings};

pub(crate) const SAMPLE_SOURCE: &str = "Пример";

pub(crate) const BRAIN_FOLDERS: [(&str, &str, &str, &str); 6] = [
    ("inbox", "Входящие", "inbox", "Запишите идею подарка или сохраните ссылку, чтобы разобрать позже."),
    ("me", "О себе", "home", "Запишите, как к вам обращаться и в какое время вам удобно созваниваться."),
    ("projects", "Проекты", "rocket", "Соберите в одной теме билеты и план поездки, а в другой — смету на ремонт."),
    ("areas", "Сферы", "layers", "Храните здесь то, чем занимаетесь регулярно, например план тренировок или семейный бюджет."),
    ("knowledge", "База знаний", "book", "Сохраните рецепт любимого пирога или инструкцию по настройке принтера."),
    ("archive", "Архив", "folder", "Перенесите сюда план прошлой поездки или записи о законченном ремонте."),
];

pub(crate) fn is_demo_topic(topic: &Topic) -> bool {
    topic.id == "tokyo" && topic.title == "Поездка в Токио" && topic.subtitle == "Маршрут и места"
}

pub(crate) fn topics() -> Vec<Topic> {
    let now = chrono::Utc::now().to_rfc3339();
    [
        (
            "today",
            "Вся моя память",
            "layers",
            "#453425",
            false,
            "Главное пространство вашей памяти. Сюда попадают мысли, заметки и созвоны.",
        ),
        (
            "home",
            "Личное",
            "home",
            "#423135",
            true,
            "Личное пространство. По умолчанию скрыто от облачных нейросетей.",
        ),
    ]
    .into_iter()
    .map(
        |(id, title, icon, color, private_by_default, summary)| Topic {
            id: id.into(),
            parent_id: None,
            group: "Главное".into(),
            title: title.into(),
            subtitle: String::new(),
            icon: icon.into(),
            icon_bg: color.into(),
            updated_at: now.clone(),
            unread: 0,
            summary: summary.into(),
            private_by_default,
            tasks: vec![],
            notes: vec![],
        },
    )
    .collect()
}

pub(crate) fn settings() -> VaultSettings {
    let ai_connections = [
        ("claude", "Claude", "✳", "#db967c", "Помощник Anthropic"),
        ("chatgpt", "ChatGPT", "◎", "#80b89e", "Помощник OpenAI"),
        ("gemini", "Gemini", "✦", "#8eaef1", "Помощник Google"),
        (
            "code",
            "Claude Code & Cursor",
            "⌘",
            "#b2a1d7",
            "Помощники для работы с кодом",
        ),
        (
            "local",
            "Локально на Mac",
            "▣",
            "#bbb9b3",
            "Модель на вашем компьютере",
        ),
    ]
    .into_iter()
    .map(|(id, name, icon, color, description)| {
        let local = id == "local";
        AiConnection {
            id: id.into(),
            name: name.into(),
            icon: icon.into(),
            color: color.into(),
            description: description.into(),
            enabled: false,
            allowed_topics: if local {
                vec!["today".into(), "home".into()]
            } else {
                vec![]
            },
            allow_all_public: !local,
            model: None,
            reasoning_effort: None,
        }
    })
    .collect();

    let app_sources = [
        (
            "granola",
            "Granola",
            "🎙",
            "#b6c69b",
            "Заметки и решения со встреч",
            Some("granola"),
        ),
        (
            "telegram",
            "Telegram",
            "➤",
            "#78b5d1",
            "Сохранённые сообщения",
            None,
        ),
        (
            "apple-notes",
            "Заметки Apple",
            "📝",
            "#d8bf75",
            "Заметки с ваших устройств",
            None,
        ),
        (
            "files",
            "Файлы и PDF",
            "📄",
            "#a3b3bd",
            "Документы с компьютера",
            None,
        ),
        (
            "calendar",
            "Календарь",
            "📅",
            "#cf948d",
            "Встречи и события",
            None,
        ),
    ]
    .into_iter()
    .map(
        |(id, name, icon, color, description, plugin_id)| AppSource {
            id: id.into(),
            name: name.into(),
            icon: icon.into(),
            color: color.into(),
            description: description.into(),
            enabled: false,
            status: "Не подключено".into(),
            plugin_id: plugin_id.map(String::from),
        },
    )
    .collect();

    let devices = [
        (
            "mac",
            "Этот MacBook Pro",
            "Локальное хранилище",
            "💻",
            "local",
        ),
        ("iphone", "Ваш iPhone", "Доступ с телефона", "📱", "mobile"),
        (
            "github",
            "Личный GitHub",
            "Копия в приватном репозитории",
            "◉",
            "git",
        ),
        (
            "server",
            "Свой сервер / Облако",
            "Дополнительная копия памяти",
            "☁",
            "server",
        ),
    ]
    .into_iter()
    .map(|(id, name, subtitle, icon, kind)| DeviceNode {
        id: id.into(),
        name: name.into(),
        subtitle: subtitle.into(),
        icon: icon.into(),
        kind: kind.into(),
        enabled: id == "mac",
        status: if id == "mac" {
            "На этом Mac"
        } else {
            "Не подключено"
        }
        .into(),
    })
    .collect();

    VaultSettings {
        ai_connections,
        app_sources,
        devices,
        touch_id_secrets: true,
        avatar_data_url: None,
    }
}
