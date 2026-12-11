import { invoke, isTauri } from "@tauri-apps/api/core";

interface Attachment {
  filename: string;
  displayName: string;
  relativePath: string;
  kind: "image" | "video" | "file";
  sizeBytes: number;
}

const mediaTypes: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  webp: "image/webp",
  gif: "image/gif",
  mp4: "video/mp4",
  mov: "video/quicktime",
  webm: "video/webm",
};
const extensions = [
  ...Object.keys(mediaTypes),
  "pdf",
  "doc",
  "docx",
  "odt",
  "rtf",
  "txt",
  "md",
  "xlsx",
  "xls",
  "csv",
  "ppt",
  "pptx",
  "zip",
  "7z",
  "rar",
  "tar",
  "gz",
];
const extension = (name: string) => name.split(".").pop()?.toLowerCase() ?? "";
export function mediaType(name: string): string | undefined {
  const ext = extension(name);
  return Object.hasOwn(mediaTypes, ext) ? mediaTypes[ext] : undefined;
}
const demoFiles = new Map<string, File>();

export async function pickAttachment(
  topicId: string,
): Promise<Attachment | null> {
  if (isTauri()) return invoke("pick_and_save_attachment", { topicId });
  // The browser demo keeps its vault (including selected files) in memory.
  const file = await new Promise<File | null>((resolve) => {
    const input = document.createElement("input");
    input.type = "file";
    input.accept = extensions.map((ext) => "." + ext).join(",");
    input.onchange = () => resolve(input.files?.[0] ?? null);
    input.oncancel = () => resolve(null);
    input.click();
  });
  if (!file) return null;
  if (file.size > 50 * 1024 * 1024)
    throw new Error("Максимальный размер вложения — 50 МБ.");
  const ext = extension(file.name);
  if (!extensions.includes(ext))
    throw new Error("Этот формат вложений не поддерживается.");
  const filename = crypto.randomUUID() + "." + ext;
  const relativePath = `topics/${topicId}/attachments/${filename}`;
  demoFiles.set(relativePath, file);
  const mime = mediaType(filename);
  return {
    filename,
    displayName: file.name,
    relativePath,
    sizeBytes: file.size,
    kind: mime?.startsWith("image/") ? "image" : mime ? "video" : "file",
  };
}

function demoFile(topicId: string, filename: string) {
  const file = demoFiles.get(`topics/${topicId}/attachments/${filename}`);
  if (!file) throw new Error("Вложение недоступно в этой папке.");
  return file;
}

export async function attachmentBlob(topicId: string, filename: string) {
  if (!isTauri()) return demoFile(topicId, filename);
  const bytes = await invoke<ArrayBuffer>("read_attachment_preview", {
    topicId,
    filename,
  });
  return new Blob([bytes], { type: mediaType(filename) });
}

export async function downloadAttachment(topicId: string, filename: string) {
  if (isTauri())
    return invoke<void>("download_attachment", { topicId, filename });
  const file = demoFile(topicId, filename);
  const link = document.createElement("a");
  link.href = URL.createObjectURL(file);
  link.download = file.name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}
