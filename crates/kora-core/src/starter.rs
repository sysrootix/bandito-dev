use crate::model::{AiConnection, AppSource, DeviceNode, Note, Topic, VaultSettings};

pub(crate) const SAMPLE_SOURCE: &str = "Пример";

pub(crate) fn is_demo_topic(topic: &Topic) -> bool {
    topic.id == "tokyo" && topic.title == "Поездка в Токио" && topic.subtitle == "Маршрут и места"
}

pub(crate) fn topics() -> Vec<Topic> {
    let now = chrono::Utc::now().to_rfc3339();
    [
        (
            "today", "Главное", "Вся моя память", "✦", "#453425",
            "Мысли и быстрые заметки", "С чего начать",
            "Сохраните сюда мысль, к которой хотите вернуться. Чтобы отыскать её позже, введите в поиск несколько слов из заметки.",
        ),
        (
            "calls", "Главное", "Созвоны (Granola)", "🎙", "#383445",
            "Решения и договорённости", "Итоги созвона о первой версии",
            "На встрече договорились показать команде короткую демонстрацию продукта. После созвона соберём вопросы в одной заметке.",
        ),
        (
            "tokyo", "Мои темы", "Поездка в Токио", "✈️", "#253a43",
            "Маршрут и места", "Первый день в Токио",
            "Утром прогуляться по парку Уэно, днём зайти в музей, а вечером встретиться у станции Сибуя. Сохранить маршрут на телефон.",
        ),
        (
            "product", "Мои темы", "Мой продукт", "🚀", "#2d3b32",
            "Идеи и обратная связь", "Что спросить после демонстрации",
            "Попросить участников найти заметку по памяти. Записать, какие слова они вводят в поиск и как понимают, что нашли нужное.",
        ),
        (
            "home", "Мои темы", "Дом и личное", "🏠", "#423135",
            "Планы для дома", "Растения на балконе",
            "На выходных пересадить базилик и мяту. Понадобятся два горшка, свежая земля и место у окна.",
        ),
    ]
    .into_iter()
    .map(|(id, group, title, icon, color, subtitle, note_title, body)| Topic {
        id: id.into(),
        group: group.into(),
        title: title.into(),
        subtitle: subtitle.into(),
        icon: icon.into(),
        icon_bg: color.into(),
        updated_at: now.clone(),
        unread: 0,
        summary: subtitle.into(),
        private_by_default: id == "home",
        tasks: vec![],
        notes: vec![Note {
            id: format!("{id}-welcome"),
            topic_id: id.into(),
            title: note_title.into(),
            body: body.into(),
            created_at: now.clone(),
            updated_at: now.clone(),
            source: SAMPLE_SOURCE.into(),
        }],
    })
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
        let mut allowed_topics = vec![
            "today".into(),
            "calls".into(),
            "tokyo".into(),
            "product".into(),
        ];
        if id == "local" {
            allowed_topics.push("home".into());
        }
        AiConnection {
            id: id.into(),
            name: name.into(),
            icon: icon.into(),
            color: color.into(),
            description: description.into(),
            enabled: false,
            allowed_topics,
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
    }
}
