// How things are written.

const NAMES = {
  ctrl: "Control", control: "Control", alt: "Option", option: "Option", shift: "Shift",
  cmd: "Command", command: "Command", super: "Command", fn: "fn",
  space: "Space", enter: "Return", escape: "Escape", tab: "Tab", backspace: "Delete",
  up: "Up", down: "Down", left: "Left", right: "Right",
  minus: "-", equal: "=", bracketleft: "[", bracketright: "]", backslash: "\\",
  semicolon: ";", quote: "'", comma: ",", period: ".", slash: "/", backquote: "`",
  mouse3: "Wheel button", mouse4: "Back side button", mouse5: "Front side button",
};

/// The keyboards of PCs have other names for these.
const PC = { ctrl: "Ctrl", control: "Ctrl", alt: "Alt", option: "Alt", cmd: "Super", command: "Super", super: "Super", enter: "Enter", backspace: "Backspace" };

export const isLinux = /Linux/.test(globalThis.navigator?.userAgent ?? "");

/// "ctrl+alt+d" becomes ["Control", "Option", "D"], or ["Ctrl", "Alt", "D"] on Linux.
export const keyNames = (keys, linux = isLinux) =>
  keys.split("+").filter(Boolean).map((part) => {
    const key = part.trim().toLowerCase();
    return (linux && PC[key]) || (NAMES[key] ?? key.replace(/^mouse/, "Mouse button ").replace(/^[^ ]+$/, (name) => name.toUpperCase()));
  });

/// "mouse5" is a button of the mouse.
export const isMouse = (keys) => keys.startsWith("mouse");

const CODES = {
  Space: "space", Enter: "enter", Tab: "tab", Backspace: "backspace",
  ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right",
  Minus: "minus", Equal: "equal", BracketLeft: "bracketleft", BracketRight: "bracketright",
  Backslash: "backslash", Semicolon: "semicolon", Quote: "quote", Comma: "comma",
  Period: "period", Slash: "slash", Backquote: "backquote",
};

/// The shortcut of a key press, or null while only Control, Option, Shift or Command is down.
export function shortcutOf({ code, ctrlKey, altKey, shiftKey, metaKey }) {
  const key = CODES[code] ?? /^(?:Key([A-Z])|Digit(\d)|(F\d{1,2}))$/.exec(code)?.slice(1).find(Boolean)?.toLowerCase();
  if (!key) return null;
  return [ctrlKey && "ctrl", altKey && "alt", shiftKey && "shift", metaKey && "cmd", key].filter(Boolean).join("+");
}

/// Like the Finder: 574 MB, 1.6 GB.
export const size = (bytes) =>
  bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;

/// How long a download still takes, from its speed since `start`: { arrived, at }. Times are in
/// milliseconds. Empty for the first three seconds: too early to say.
export function timeLeft(bytes, { arrived, start, now }) {
  const spent = (now - start.at) / 1000;
  const got = arrived - start.arrived;
  if (spent < 3 || got <= 0) return "";
  const left = ((bytes - arrived) * spent) / got;
  if (left <= 55) return `about ${Math.max(5, Math.ceil(left / 5) * 5)} seconds left`;
  const minutes = Math.max(1, Math.round(left / 60));
  return `about ${minutes} ${minutes === 1 ? "minute" : "minutes"} left`;
}

/// `timestamp`: in seconds. Share the formats within one list, so a new time zone still takes effect.
export function when(timestamp, now = new Date(), formats = {}) {
  const date = new Date(timestamp * 1000);
  if (Number.isNaN(date.getTime())) return `${date}, ${date}`;
  formats.time ??= new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
  const time = formats.time.format(date);
  if (date.toDateString() === now.toDateString()) return `Today, ${time}`;
  const sameYear = date.getFullYear() === now.getFullYear();
  const key = sameYear ? "day" : "full";
  formats[key] ??= new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", year: sameYear ? undefined : "numeric" });
  return `${formats[key].format(date)}, ${time}`;
}

/// For a search: "Réunion" and "reunion" are the same, and so are "cœur" and "coeur".
export const plain = (text) =>
  text.toLowerCase().replaceAll("œ", "oe").replaceAll("æ", "ae").replaceAll("’", "'").normalize("NFD").replace(/[\u0300-\u036f]/g, "");

/// The languages that Whisper reads best, then "auto".
export const LANGUAGES = [
  ["auto", "Find it by itself"],
  ["ar", "Arabic"], ["zh", "Chinese"], ["cs", "Czech"], ["da", "Danish"], ["nl", "Dutch"],
  ["en", "English"], ["fi", "Finnish"], ["fr", "French"], ["de", "German"], ["el", "Greek"],
  ["he", "Hebrew"], ["hi", "Hindi"], ["hu", "Hungarian"], ["id", "Indonesian"], ["it", "Italian"],
  ["ja", "Japanese"], ["ko", "Korean"], ["no", "Norwegian"], ["pl", "Polish"], ["pt", "Portuguese"],
  ["ro", "Romanian"], ["ru", "Russian"], ["es", "Spanish"], ["sv", "Swedish"], ["tr", "Turkish"],
  ["uk", "Ukrainian"], ["vi", "Vietnamese"],
];
