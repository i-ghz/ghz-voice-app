// Small helpers to build the page. A text always goes in as text, never as HTML.

/// h("button", { class: "quiet", onclick: go }, "Copy")
export function h(tag, options = {}, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(options)) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith("on")) element.addEventListener(name.slice(2), value);
    else if (name in element && name !== "list" && typeof value !== "string") element[name] = value;
    else if (name === "value") element.value = value;
    else element.setAttribute(name, value === true ? "" : value);
  }
  element.append(...children.flat().filter((child) => child !== null && child !== undefined && child !== false));
  return element;
}

/// Replaces what is in `parent`, and keeps the keyboard and the text where the person was.
export function redraw(parent, ...children) {
  const active = document.activeElement;
  const was = active !== parent && parent.contains(active) ? active : null;
  const path = was && !was.id && pathTo(parent, was);
  const { value, selectionStart, selectionEnd } = was ?? {};
  const scroll = document.scrollingElement.scrollTop;
  parent.replaceChildren(...children.flat().filter(Boolean));
  document.scrollingElement.scrollTop = scroll;
  if (!was) return;
  const now = was.id ? document.getElementById(was.id) : path.reduce((at, i) => at?.children[i], parent);
  if (now?.tagName !== was.tagName) return nearest(parent, path ?? [])?.focus({ preventScroll: true });
  now.focus({ preventScroll: true });
  if (isText(now)) {
    now.value = value;
    now.setSelectionRange(selectionStart, selectionEnd);
  }
}

/// The control to go on from when the one that had the keyboard is gone, a step that is done for
/// example: the first one of the smallest group that is still there.
function nearest(parent, path) {
  const groups = [parent];
  for (const i of path) {
    const next = groups[0].children[i];
    if (!next) break;
    groups.unshift(next);
  }
  return groups.map((group) => group.querySelector("button:enabled, input:enabled")).find(Boolean);
}

/// The place of an element, from child to child.
function pathTo(parent, element) {
  const path = [];
  for (let at = element; at !== parent; at = at.parentElement) {
    path.unshift([...at.parentElement.children].indexOf(at));
  }
  return path;
}

const isText = (element) =>
  element.tagName === "TEXTAREA" || (element.tagName === "INPUT" && ["text", "password", "search"].includes(element.type));

/// The icon of the app: five bars, like a voice.
export function bars() {
  return h("span", { class: "bars", "aria-hidden": "true" }, ...Array.from({ length: 5 }, () => h("i")));
}

const shape = [0.45, 0.75, 1, 0.65, 0.4];

/// `each`: the five bars. `level`: from 0 to 1.
export function setLevel(each, level) {
  each.forEach((bar, i) => {
    bar.style.transform = `scaleY(${Math.max(0.16, Math.min(1, level * shape[i] * 1.2))})`;
  });
}
