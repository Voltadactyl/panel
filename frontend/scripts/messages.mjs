// Finds every text of the panel, and updates src/messages/*/en.json: pnpm messages
import { globSync, readFileSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { fileURLToPath } from "node:url"

import ts from "typescript"

const ROOT = join(fileURLToPath(import.meta.url), "../..")
const FUNCTIONS = ["t", "message", "title"]

const read = (path) => readFileSync(join(ROOT, path), "utf8")

/** The texts given to t, message and title, and to the keyName of T. */
export function panelTexts() {
  const found = new Set()
  for (const path of globSync("src/**/*.{ts,tsx}", { cwd: ROOT })) {
    if (path.includes(".test.")) continue
    const file = ts.createSourceFile(path, read(path), 99, true)
    const add = (node) =>
      node && ts.isStringLiteralLike(node) && found.add(node.text)
    const visit = (node) => {
      if (
        ts.isCallExpression(node) &&
        FUNCTIONS.includes(node.expression.getText())
      ) {
        add(node.arguments[0])
      } else if (ts.isJsxAttribute(node) && node.name.getText() === "keyName") {
        add(node.initializer?.expression ?? node.initializer)
      }
      ts.forEachChild(node, visit)
    }
    visit(file)
  }
  return [...found].sort()
}

/** The errors in the Rust code, and the texts that actions pass to say. */
export function backendErrors() {
  const found = new Set()
  for (const path of globSync("../backend/src/**/*.rs", { cwd: ROOT })) {
    const code = read(path).split("#[cfg(test)]")[0]
    const errors =
      /(?:Invalid|Conflict|NotFound|Refused|BadGateway|Forbidden|Unauthorized|Unavailable|TooMany|invalid)\(\s*(?:format!\(\s*)?"((?:[^"\\]|\\.)*)"/g
    for (const [, text] of code.matchAll(errors)) {
      let count = 0
      found.add(
        text
          .replace(/\\\n\s*/g, "")
          .replaceAll('\\"', '"')
          .replace(/\{\}/g, () => `{value${++count === 1 ? "" : count}}`)
      )
    }
  }
  for (const path of globSync("src/**/*.ts", { cwd: ROOT })) {
    for (const [, text] of read(path).matchAll(
      /\bsay\((?:[^()"]*\?\? )?\s*"([^"]+)"/g
    ))
      found.add(text)
  }
  return [...found].sort()
}

export function readMessages(kind, language) {
  return JSON.parse(read(`src/messages/${kind}/${language}.json`))
}

function write(kind, texts) {
  const messages = Object.fromEntries(texts.map((text) => [text, text]))
  const path = join(ROOT, `src/messages/${kind}/en.json`)
  writeFileSync(path, `${JSON.stringify(messages, null, 2)}\n`)
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  write("panel", panelTexts())
  // Other texts of the backend, such as the names of settings, are only in the file itself.
  const known = Object.keys(readMessages("backend", "en"))
  write("backend", [...new Set([...known, ...backendErrors()])].sort())
}
