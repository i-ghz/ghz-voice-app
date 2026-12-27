// Our own controls. Each one works with the keyboard and tells a screen reader what it is.

import { h } from "./dom.js";
import { keyNames, shortcutOf } from "./format.js";

/// While a control is busy, an open list for example, the page is not drawn again under it.
/// `main.js` looks at the attribute, and waits for the event.
const busy = (element) => element.toggleAttribute("data-busy", true);
const free = (element) => {
  element.removeAttribute("data-busy");
  element.dispatchEvent(new Event("free", { bubbles: true }));
};

export const button = (text, onclick, options = {}) => h("button", { type: "button", onclick, ...options }, text);

export const keys = (shortcut) =>
  h("span", { class: "keys" }, ...keyNames(shortcut).flatMap((name, i) => [i ? " " : null, h("kbd", {}, name)]));

/// On or off.
export function toggle(id, label, help, checked, change) {
  const input = h("input", { type: "checkbox", role: "switch", id, checked, "aria-describedby": help ? `${id}-help` : null });
  input.addEventListener("change", () => change(input.checked));
  return h("div", { class: "row" },
    h("div", {}, h("label", { for: id }, label), help && h("p", { class: "help", id: `${id}-help` }, help)),
    input);
}

/// One choice among a few, all visible. `options`: { value, label, help, extra }.
export function choice(name, legend, options, value, change) {
  return h("div", { class: "choice", role: "radiogroup", "aria-label": legend },
    ...options.map((option) => {
      const id = `${name}-${option.value}`.replaceAll(/[^\w-]/g, "-");
      const input = h("input", { type: "radio", name, id, value: option.value, checked: option.value === value, disabled: option.disabled === true });
      input.addEventListener("change", () => change(option.value));
      return h("div", { class: "row" },
        input,
        h("div", { class: "grow" }, h("label", { for: id }, option.label), option.help && h("p", { class: "help" }, option.help)),
        option.extra);
    }));
}

export function field(id, label, value, change, options = {}) {
  const { help, ...rest } = options;
  const input = h("input", { type: "text", id, spellcheck: "false", autocomplete: "off", autocorrect: "off", autocapitalize: "off", "aria-describedby": help ? `${id}-help` : null, ...rest });
  input.value = value;
  input.addEventListener("change", () => change(input.value.trim()));
  return h("div", { class: "field" }, h("label", { for: id }, label), input, help && h("p", { class: "help", id: `${id}-help` }, help));
}

/// One choice in a long list. `options`: [value, label].
export function select(id, label, options, value, change) {
  const current = Math.max(0, options.findIndex(([v]) => v === value));
  const list = h("ul", { role: "listbox", id: `${id}-list`, "aria-label": label, hidden: true });
  const opener = h("button", {
    type: "button", id, class: "select", role: "combobox",
    "aria-haspopup": "listbox", "aria-expanded": "false", "aria-controls": `${id}-list`, "aria-labelledby": `${id}-label ${id}`,
  }, options[current]?.[1] ?? "");
  const items = options.map(([, text], i) =>
    h("li", {
      role: "option", id: `${id}-${i}`, "aria-selected": String(i === current),
      onclick: () => pick(i), onpointermove: () => i !== at && point(i),
    }, text));
  list.append(...items);
  let at = current;
  let typed = "";
  let typedAt = 0;

  const isOpen = () => !list.hidden;
  const point = (i) => {
    items[at]?.classList.remove("at");
    at = Math.min(items.length - 1, Math.max(0, i));
    items[at].classList.add("at");
    opener.setAttribute("aria-activedescendant", items[at].id);
  };
  const open = () => {
    opener.focus(); // a click on a button does not do it in WebKit
    list.hidden = false;
    busy(list);
    opener.setAttribute("aria-expanded", "true");
    point(current);
    items[at].scrollIntoView({ block: "nearest" });
  };
  const close = () => {
    if (!isOpen()) return;
    list.hidden = true;
    opener.setAttribute("aria-expanded", "false");
    opener.removeAttribute("aria-activedescendant");
    free(list);
  };
  const pick = (i) => {
    close();
    opener.textContent = options[i][1];
    if (i !== current) change(options[i][0]);
  };
  // The list closes when the button loses the keyboard: a click in it must not take it.
  list.addEventListener("pointerdown", (event) => event.preventDefault());
  opener.addEventListener("click", () => (isOpen() ? close() : open()));
  opener.addEventListener("blur", close);
  opener.addEventListener("keydown", (event) => {
    const moves = { ArrowDown: at + 1, ArrowUp: at - 1, Home: 0, End: items.length - 1 };
    if (event.key in moves) {
      event.preventDefault();
      if (!isOpen()) return open();
      point(moves[event.key]);
    } else if (isOpen() && ["Enter", " "].includes(event.key)) {
      event.preventDefault();
      pick(at);
    } else if (isOpen() && event.key === "Escape") {
      event.preventDefault();
      close();
    } else if (event.key.length === 1 && event.key !== " " && !event.metaKey && !event.ctrlKey) {
      // Typing "fr" goes to French.
      typed = event.timeStamp - typedAt < 700 ? typed + event.key : event.key;
      typedAt = event.timeStamp;
      const found = options.findIndex(([, text]) => text.toLowerCase().startsWith(typed.toLowerCase()));
      if (found >= 0) {
        if (!isOpen()) open();
        point(found);
      }
    }
    if (isOpen()) items[at].scrollIntoView({ block: "nearest" });
  });
  return h("div", { class: "field" }, h("span", { class: "label", id: `${id}-label` }, label), h("div", { class: "anchor" }, opener, list));
}

/// A shortcut, and a button to press another one. `change` receives "" to have none. `pickMouse`
/// says when a button of the mouse can be pressed too: `main.js` then sends "mouse-button".
export function shortcut(id, label, help, value, change, { fn = false, pickMouse = null } = {}) {
  const shown = h("span", { class: "shortcut" }, value ? keys(value) : "None");
  const row = h("div", { class: "row" });
  // Another window in front ends it.
  const again = () => pickMouse(true);
  const stop = () => {
    row.removeEventListener("keydown", listen, true);
    if (pickMouse) {
      removeEventListener("mouse-button", click);
      removeEventListener("focus", again);
      pickMouse(false);
    }
    draw();
    row.querySelector("button").focus();
    free(row);
  };
  const listen = (event) => {
    if (event.key === "Tab" && !event.ctrlKey && !event.altKey && !event.metaKey) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") return stop();
    const pressed = shortcutOf(event);
    if (pressed) take(pressed);
  };
  const click = ({ detail }) => take(detail);
  const take = (pressed) => {
    stop();
    if (pressed !== value) change(pressed);
  };
  const record = () => {
    busy(row);
    const others = [
      fn && value !== "fn" && button("Use fn", () => { stop(); change("fn"); }),
      value && button("None", () => { stop(); change(""); }),
    ];
    row.replaceChildren(
      h("p", { class: "grow", role: "status" }, pickMouse ? "Press the new shortcut, or a button of the mouse: the wheel, or one on the side." : "Press the new shortcut."),
      ...others.filter(Boolean),
      button("Cancel", stop));
    row.addEventListener("keydown", listen, true);
    if (pickMouse) {
      addEventListener("mouse-button", click);
      addEventListener("focus", again);
      pickMouse(true);
    }
    row.querySelector("button:last-child").focus();
  };
  const draw = () => row.replaceChildren(
    h("div", { class: "grow" }, h("span", { class: "label" }, label), h("p", { class: "help" }, help)),
    shown,
    button("Change", record, { id, "aria-label": `Change: ${label}` }));
  draw();
  return row;
}

/// Asks before something that cannot be undone.
export function confirm(question, detail, yes) {
  return new Promise((resolve) => {
    const dialog = h("dialog", { "aria-labelledby": "ask" },
      h("h2", { id: "ask" }, question),
      h("p", {}, detail),
      h("div", { class: "actions" },
        button("Cancel", () => dialog.close()),
        button(yes, () => dialog.close("yes"), { class: "strong" })));
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(dialog.returnValue === "yes");
    });
    document.body.append(dialog);
    dialog.showModal();
  });
}
