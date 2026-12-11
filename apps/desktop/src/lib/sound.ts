export type SoundPack = "soft" | "mechanical" | "glass" | "off";
type SoundKind = "click" | "toggle" | "success" | "nav";

const storageKey = "bandito.soundPack";
const pitchByKind = { click: 1, toggle: 1.1, success: 1.25, nav: 0.92 };
let currentPack: SoundPack | undefined;
let context: AudioContext | undefined;
let latestRequest = 0;

export function getSoundPack(): SoundPack {
  if (currentPack) return currentPack;
  currentPack = "soft";
  try {
    const stored = localStorage.getItem(storageKey);
    if (stored === "mechanical" || stored === "glass" || stored === "off")
      currentPack = stored;
  } catch {
    // Storage can be disabled in a private webview.
  }
  return currentPack;
}

export function setSoundPack(pack: SoundPack) {
  currentPack = pack;
  try {
    localStorage.setItem(storageKey, pack);
  } catch {
    // Keep the selection for the rest of the session.
  }
}

function striker(audio: AudioContext, now: number, pitch: number) {
  return function strike(
    type: OscillatorType,
    hz: number,
    endHz: number,
    delay: number,
    length: number,
    level: number,
    cutoff?: number,
  ) {
    const start = now + delay;
    const end = start + length;
    const oscillator = audio.createOscillator();
    oscillator.type = type;
    oscillator.frequency.setValueAtTime(hz * pitch, start);
    oscillator.frequency.exponentialRampToValueAtTime(endHz * pitch, end);

    const gain = audio.createGain();
    gain.gain.setValueAtTime(0.0001, start);
    gain.gain.exponentialRampToValueAtTime(level, start + 0.001);
    gain.gain.exponentialRampToValueAtTime(0.0001, end);
    const filter = cutoff ? audio.createBiquadFilter() : undefined;
    if (filter && cutoff) {
      filter.type = "lowpass";
      filter.frequency.value = cutoff * pitch;
      oscillator.connect(filter).connect(gain);
    } else {
      oscillator.connect(gain);
    }
    gain.connect(audio.destination);
    oscillator.onended = () => {
      oscillator.disconnect();
      filter?.disconnect();
      gain.disconnect();
    };
    oscillator.start(start);
    oscillator.stop(end);
  };
}

function renderSound(
  audio: AudioContext,
  pack: Exclude<SoundPack, "off">,
  kind: SoundKind,
) {
  const pitch = pitchByKind[kind] * (0.96 + Math.random() * 0.08);
  const strike = striker(audio, audio.currentTime, pitch);

  switch (pack) {
    case "soft":
      strike("triangle", 680, 270, 0, 0.018, 0.07, 1350);
      break;
    case "mechanical":
      strike("square", 1350, 740, 0, 0.008, 0.045, 2100);
      strike("triangle", 630, 360, 0.01, 0.012, 0.06);
      break;
    case "glass":
      strike("sine", 1770, 1740, 0, 0.028, 0.045);
      strike("sine", 4410, 4360, 0, 0.018, 0.02);
      break;
  }
}

export function playSound(kind: SoundKind = "click") {
  const request = ++latestRequest;
  const pack = getSoundPack();
  if (pack === "off") return;
  withAudio((audio) => {
    if (request === latestRequest && pack === getSoundPack())
      renderSound(audio, pack, kind);
  });
}

function withAudio(render: (audio: AudioContext) => void) {
  if (typeof AudioContext === "undefined") return;
  try {
    if (!context || context.state === "closed") context = new AudioContext();
    const audio = context;
    if (audio.state === "running") render(audio);
    else
      void audio
        .resume()
        .then(() => {
          if (audio.state === "running") render(audio);
        })
        .catch(() => {});
  } catch {
    // Interface actions still work when the audio device is unavailable.
  }
}

export const typingLabels = {
  soft: "Мягкий тактильный",
  thock: "Механика Thock",
  typewriter: "Печатная машинка",
  subtle: "Тихий шёпот",
} as const;
export type TypingStyle = keyof typeof typingLabels;
type KeyKind = "character" | "space" | "enter" | "backspace";

function stored(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function persist(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    /* Session state still works. */
  }
}
const storedStyle = stored("bandito.typingStyle");
let typingStyle: TypingStyle =
  storedStyle && Object.prototype.hasOwnProperty.call(typingLabels, storedStyle)
    ? (storedStyle as TypingStyle)
    : "soft";
let typingEnabled = stored("bandito.typingEnabled") !== "false";
const listeners = new Set<() => void>();

export const getTypingEnabled = () => typingEnabled;
export const getTypingStyle = () => typingStyle;
export function setTypingStyle(style: TypingStyle) {
  typingStyle = style;
  persist("bandito.typingStyle", style);
}
export function setTypingEnabled(enabled: boolean) {
  typingEnabled = enabled;
  persist("bandito.typingEnabled", String(enabled));
  for (const listener of listeners) listener();
}

const profiles = {
  soft: {
    wave: "triangle",
    hz: 490,
    length: 0.036,
    level: 0.035,
    cutoff: 1400,
  },
  thock: {
    wave: "triangle",
    hz: 245,
    length: 0.065,
    level: 0.055,
    cutoff: 900,
  },
  typewriter: {
    wave: "square",
    hz: 970,
    length: 0.024,
    level: 0.023,
    cutoff: 2100,
  },
  subtle: { wave: "sine", hz: 420, length: 0.023, level: 0.014, cutoff: 800 },
} as const;

function renderKey(audio: AudioContext, kind: KeyKind, delay = 0) {
  const profile = profiles[typingStyle];
  const strike = striker(
    audio,
    audio.currentTime + delay,
    0.94 + Math.random() * 0.12,
  );
  const hz =
    profile.hz *
    { character: 1, space: 0.62, enter: 1.12, backspace: 0.78 }[kind];
  const level = profile.level * (0.9 + Math.random() * 0.2);
  const muted = kind === "backspace";
  strike(
    muted ? "sine" : profile.wave,
    hz,
    hz * 0.44,
    0,
    profile.length * (kind === "space" ? 1.4 : 1),
    muted ? level * 0.65 : level,
    profile.cutoff,
  );
  if (kind === "enter")
    strike(
      "triangle",
      hz * 0.8,
      hz * 0.45,
      0.032,
      0.026,
      level * 0.75,
      profile.cutoff,
    );
}

export function previewTyping() {
  withAudio((audio) => {
    renderKey(audio, "character");
    renderKey(audio, "character", 0.105);
    renderKey(audio, "space", 0.24);
    renderKey(audio, "enter", 0.39);
  });
}

export function listenForTypingSounds() {
  const textInputs = new Set([
    "text",
    "search",
    "email",
    "url",
    "tel",
    "password",
    "number",
  ]);
  let generation = 0;
  function keydown(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.isComposing) return;
    const target = event.target;
    if (
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement
    ) {
      if (
        target.readOnly ||
        target.disabled ||
        (target instanceof HTMLInputElement && !textInputs.has(target.type))
      )
        return;
    } else if (!(target instanceof HTMLElement && target.isContentEditable))
      return;
    let kind: KeyKind;
    switch (event.key) {
      case " ":
        kind = "space";
        break;
      case "Enter":
        kind = "enter";
        break;
      case "Backspace":
        kind = "backspace";
        break;
      default:
        if (Array.from(event.key).length !== 1) return;
        kind = "character";
    }
    const request = ++generation;
    withAudio((audio) => {
      if (request === generation) renderKey(audio, kind);
    });
  }
  function sync() {
    generation++;
    if (typingEnabled) document.addEventListener("keydown", keydown, true);
    else document.removeEventListener("keydown", keydown, true);
  }
  sync();
  listeners.add(sync);
  return () => {
    generation++;
    listeners.delete(sync);
    document.removeEventListener("keydown", keydown, true);
  };
}

const toggles =
  'input[type="checkbox"], input[type="radio"], [role="checkbox"], [role="radio"], [role="switch"], [aria-pressed]';
const controls =
  'button, a[href], summary, [role="button"], [role="tab"], [role="option"], ' +
  toggles;

export function listenForInterfaceSounds() {
  function controlAt(target: EventTarget | null) {
    if (!(target instanceof Element) || target.closest("[data-sound-preview]"))
      return;
    const control =
      target.closest(controls) ?? target.closest("label")?.control;
    if (
      control?.matches(controls) &&
      !control.closest(':disabled, [aria-disabled="true"], [inert]')
    )
      return control;
  }

  function soundFor(control: Element) {
    if (control.matches(toggles)) playSound("toggle");
    else if (control.closest('nav, [role="tab"], .topic-link, .overview'))
      playSound("nav");
    else playSound();
  }

  function pointerDown(event: PointerEvent) {
    if (event.button !== 0 || !event.isPrimary) return;
    const control = controlAt(event.target);
    if (control) soundFor(control);
  }

  // WebKit forwards label activation to its checkbox with click.detail === 0,
  // the same value as a genuine keyboard click. The label already sounded on press.
  let forwardedControl: HTMLElement | null = null;
  let resetLabel: ReturnType<typeof setTimeout> | undefined;
  function keyboardClick(event: MouseEvent) {
    if (!(event.target instanceof Element)) return;
    if (event.detail !== 0) {
      const label = event.target.closest("label");
      if (label?.control && !event.target.closest(controls)) {
        forwardedControl = label.control;
        clearTimeout(resetLabel);
        resetLabel = setTimeout(() => {
          forwardedControl = null;
        }, 0);
      }
      return;
    }
    const control = controlAt(event.target);
    if (control && control !== forwardedControl) soundFor(control);
    forwardedControl = null;
  }

  document.addEventListener("pointerdown", pointerDown, true);
  document.addEventListener("click", keyboardClick, true);
  return () => {
    clearTimeout(resetLabel);
    document.removeEventListener("pointerdown", pointerDown, true);
    document.removeEventListener("click", keyboardClick, true);
  };
}
