use super::{with_services, Result, Shared, State, Topic};
use std::{
    collections::{HashMap, HashSet},
    io::{Seek, Write},
};

fn unique(title: &str, used: &mut HashSet<String>) -> String {
    let text: String = title
        .chars()
        .take(60)
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|#[]^".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let base = text.trim_matches([' ', '.']);
    let base = if base.is_empty() { "Untitled" } else { base };
    let stem = base
        .split('.')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
        });
    let base = if reserved {
        format!("_{base}")
    } else {
        base.to_string()
    };
    let mut candidate = base.clone();
    let mut suffix = 2;
    while !used.insert(candidate.to_lowercase()) {
        candidate = format!("{base} ({suffix})");
        suffix += 1;
    }
    candidate
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}

// ZIP32, stored entries, UTF-8 names. Every narrowing conversion is checked.
fn archive(mut out: impl Write + Seek, topics: &[Topic]) -> anyhow::Result<()> {
    let mut central = Vec::new();
    let mut count = 0u16;
    let mut add = |name: String, data: &[u8]| -> anyhow::Result<()> {
        let offset = u32::try_from(out.stream_position()?)?;
        let size = u32::try_from(data.len())?;
        let len = u16::try_from(name.len())?;
        count = count
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Too many entries"))?;
        let mut header = vec![20, 0, 0, 8, 0, 0, 0, 0, 33, 0];
        header.extend(crc32(data).to_le_bytes());
        header.extend(size.to_le_bytes());
        header.extend(size.to_le_bytes());
        header.extend(len.to_le_bytes());
        header.extend([0, 0]);
        out.write_all(b"PK\x03\x04")?;
        out.write_all(&header)?;
        out.write_all(name.as_bytes())?;
        out.write_all(data)?;
        central.extend(b"PK\x01\x02\x14\x00");
        central.extend(header);
        central.extend([0; 10]);
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
        Ok(())
    };
    let mut siblings = HashMap::new();
    let names: HashMap<_, _> = topics
        .iter()
        .map(|t| {
            (
                &t.id,
                unique(&t.title, siblings.entry(t.parent_id.as_ref()).or_default()),
            )
        })
        .collect();
    let by_id: HashMap<_, _> = topics.iter().map(|t| (&t.id, t)).collect();
    for topic in topics {
        let mut path = Vec::new();
        let mut current = Some(topic);
        while let Some(t) = current {
            anyhow::ensure!(path.len() < topics.len(), "Cyclic topic hierarchy");
            path.push(names[&t.id].as_str());
            current = t.parent_id.as_ref().and_then(|id| by_id.get(id).copied());
        }
        path.reverse();
        let folder = path.join("/");
        add(format!("{folder}/"), &[])?;
        let mut taken = HashSet::new();
        for note in &topic.notes {
            let name = unique(&note.title, &mut taken);
            let heading = format!("# {}", note.title);
            let markdown = if note.body.lines().next() == Some(heading.as_str()) {
                note.body.clone()
            } else {
                format!("{heading}\n\n{}\n", note.body)
            };
            add(format!("{folder}/{name}.md"), markdown.as_bytes())?;
        }
    }
    let start = u32::try_from(out.stream_position()?)?;
    out.write_all(&central)?;
    out.write_all(b"PK\x05\x06\0\0\0\0")?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&count.to_le_bytes())?;
    out.write_all(&u32::try_from(central.len())?.to_le_bytes())?;
    out.write_all(&start.to_le_bytes())?;
    out.write_all(&[0, 0])?;
    Ok(())
}

#[tauri::command]
pub(super) async fn export_vault_obsidian_zip(state: State<'_, Shared>) -> Result<bool> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .set_file_name("Bandito-Memory-Export.zip")
        .add_filter("ZIP", &["zip"])
        .save_file()
        .await
    else {
        return Ok(false);
    };
    let topics = with_services(state, |s| s.vault.list_topics().map_err(|e| e.to_string())).await?;
    tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<bool> {
        let dest = file.path();
        let mut temp = tempfile::NamedTempFile::new_in(
            dest.parent()
                .ok_or_else(|| anyhow::anyhow!("Invalid destination"))?,
        )?;
        archive(&mut temp, &topics)?;
        temp.persist(dest)?;
        Ok(true)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[test]
fn stored_markdown_export() -> anyhow::Result<()> {
    let tmp = tempfile::tempdir()?;
    let vault = super::Vault::open(tmp.path())?;
    vault.create_topic("exporttest", "group", "Тема")?;
    vault.create_note("exporttest", "../Name", "[[Link]]", "test")?;
    vault.create_note("exporttest", "../Name", "Second", "test")?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    archive(&mut bytes, &vault.list_topics()?)?;
    let data = bytes.into_inner();
    let text = String::from_utf8_lossy(&data);
    assert!(
        text.contains("Тема/_Name.md")
            && text.contains("_Name (2).md")
            && text.contains("[[Link]]")
    );
    assert_eq!(unique("con", &mut HashSet::new()), "_con");
    #[cfg(target_os = "macos")]
    {
        let file = tmp.path().join("test.zip");
        std::fs::write(&file, &data)?;
        assert!(std::process::Command::new("/usr/bin/unzip")
            .arg("-tqq")
            .arg(file)
            .status()?
            .success());
    }
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
    let end = &data[data.len() - 22..];
    assert_eq!(&end[..4], b"PK\x05\x06");
    let start = u32::from_le_bytes(end[16..20].try_into()?) as usize;
    assert_eq!(&data[start..start + 4], b"PK\x01\x02");
    Ok(())
}
