// Boot the wasm UI from a file, not an inline script, so the Content-Security-Policy needs no 'unsafe-inline'.
import init from "/ui/flanforge-webui.js";

init();
