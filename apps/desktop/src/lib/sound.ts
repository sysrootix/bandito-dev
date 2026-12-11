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

function renderSound(
  audio: AudioContext,
  pack: Exclude<SoundPack, "off">,
  kind: SoundKind,
) {
  const now = audio.currentTime;
  const pitch = pitchByKind[kind] * (0.96 + Math.random() * 0.08);

  function strike(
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
  }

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
  if (pack === "off" || typeof AudioContext === "undefined") return;
  try {
    if (!context || context.state === "closed") context = new AudioContext();
    const audio = context;
    if (audio.state === "running") renderSound(audio, pack, kind);
    else {
      void audio
        .resume()
        .then(() => {
          if (
            request === latestRequest &&
            audio.state === "running" &&
            pack === getSoundPack()
          ) {
            renderSound(audio, pack, kind);
          }
        })
        .catch(() => {});
    }
  } catch {
    // Interface actions still work when the audio device is unavailable.
  }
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
