// What a dictation needs before it can run.

/// True when nothing is missing. Accessibility only serves to paste.
export const isReady = (setup, settings) =>
  setup.microphone === "granted" && setup.speech && setup.fn_key && (setup.accessibility || !settings.paste);
