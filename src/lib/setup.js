// What a dictation needs before it can run.

/// True when nothing is missing. Pressing keys in the other apps only serves to paste.
export const isReady = (setup, settings) =>
  setup?.microphone === "granted" && setup.speech && setup.fn_key && (setup.control === "granted" || !settings.paste);
