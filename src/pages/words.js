// The personal dictionary, and the phrases.

import { button } from "../lib/controls.js";
import { h } from "../lib/dom.js";

export const words = {
  draw(app) {
    return [
      pairs(app, {
        list: "words",
        title: "Dictionary",
        help: "For the names and the words that come out wrong. Leave the first box empty if you do not know what it hears: Whisper then only learns the word.",
        alone: true,
        from: { name: "heard", label: "When it hears", placeholder: "post gres" },
        to: { name: "written", label: "Write", placeholder: "Postgres" },
        add: "Add a word",
      }),
      pairs(app, {
        list: "phrases",
        title: "Phrases",
        help: "Say a few words, and get a text you wrote once: an address, a signature, a prompt. A phrase of one word only works when you say nothing else.",
        from: { name: "said", label: "When you say", placeholder: "my address" },
        to: { name: "text", label: "Write", placeholder: "1 Example Street, Exampletown", long: true },
        add: "Add a phrase",
      }),
    ];
  },
};

function pairs(app, { list, title, help, from, to, add, alone }) {
  const { state } = app;
  const lines = () => state.settings[list];
  const draft = () => state.drafts[list];
  const count = lines().length;
  const rows = draft() ? [...lines(), draft()] : lines();
  const isWhole = (line) => line[from.name].trim() && line[to.name].trim();
  const change = (at, name, value) => {
    if (at < count) {
      const line = { ...lines()[at], [name]: value };
      // An emptied line comes back as it was: "Remove" is there to remove it.
      return isWhole(line) ? app.change({ [list]: lines().with(at, line) }) : app.draw({ always: true });
    }
    state.drafts[list] = { ...draft(), [name]: value };
    // A word alone: heard as it is written.
    if (alone && name === to.name && value.trim() && !draft()[from.name].trim()) draft()[from.name] = value;
    if (isWhole(draft())) {
      const line = draft();
      state.drafts[list] = null;
      app.change({ [list]: [...lines(), line] });
    }
  };
  const remove = (at) => {
    if (at < count) return app.change({ [list]: lines().toSpliced(at, 1) });
    state.drafts[list] = null;
    app.draw();
  };
  const input = (side, at, value) => {
    const id = `${list}-${at}-${side.name}`;
    const box = h(side.long ? "textarea" : "input", {
      id, type: side.long ? null : "text", rows: side.long ? "2" : null, placeholder: side.placeholder,
      spellcheck: "false", autocomplete: "off", "aria-label": `${side.label}, line ${at + 1}`,
    });
    box.value = value;
    box.addEventListener("change", () => change(at, side.name, box.value));
    return box;
  };
  const start = () => {
    state.drafts[list] ??= { [from.name]: "", [to.name]: "" };
    app.draw();
    document.getElementById(`${list}-${count}-${from.name}`).focus();
  };
  return h("section", {},
    h("h2", {}, title),
    h("p", { class: "help" }, help),
    rows.length > 0 && h("div", { class: "pairs" },
      h("div", { class: "pair titles", "aria-hidden": "true" }, h("span", {}, from.label), h("span", {}, to.label)),
      ...rows.map((row, at) => h("div", { class: "pair" },
        input(from, at, row[from.name]),
        input(to, at, row[to.name]),
        button("Remove", () => remove(at), { class: "quiet", "aria-label": `Remove line ${at + 1}` })))),
    button(add, start));
}
