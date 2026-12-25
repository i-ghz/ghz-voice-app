// Shows the windows in a browser, with a pretend app behind them: npm run preview
// It sends the same security rules as the real app, so a page that breaks them breaks here too.

import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
import { extname, join, normalize } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const TYPES = { ".html": "text/html; charset=utf-8", ".css": "text/css", ".js": "text/javascript", ".woff2": "font/woff2" };
const { app } = JSON.parse(await readFile(join(root, "src-tauri/tauri.conf.json"), "utf8"));

export function serve(port = 0) {
  const server = createServer(async (request, response) => {
    const path = normalize(new URL(request.url, "http://localhost").pathname);
    const file = path === "/mock.js" ? join(root, "tests/mock.js") : join(root, "src", path === "/" ? "index.html" : path);
    try {
      let body = await readFile(file);
      if (file.endsWith(".html")) body = body.toString().replace("<script", '<script src="mock.js"></script>\n    <script');
      response.writeHead(200, { "content-type": TYPES[extname(file)] ?? "text/plain", "content-security-policy": app.security.csp });
      response.end(body);
    } catch {
      response.writeHead(404).end();
    }
  });
  return new Promise((resolve) => {
    server.listen(port, "127.0.0.1", () => resolve({ url: `http://127.0.0.1:${server.address().port}`, stop: () => server.close() }));
  });
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const { url } = await serve(4180);
  console.log(`Main window: ${url}/\nFirst start: ${url}/?scene=new\nThe bar:     ${url}/pill.html`);
}
