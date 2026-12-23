import ts from "typescript"
import { dependencyPlan } from "./deps.mjs"
import { existsSync, readFileSync, writeFileSync } from "node:fs"
import { basename, join, resolve } from "node:path"
import { pathToFileURL } from "node:url"

// Only the static layout crosses into the existing Rui compiler. JS expressions
// stay in the JS module; references from Rust consist solely of numeric slots.
function input() {
  const paths = ["src/App.tsx", "src/App.jsx"].filter(existsSync)
  if (paths.length !== 1) throw Error("expected exactly one of src/App.tsx and src/App.jsx")
  return paths[0]
}

export function compile(source, entry = input(), adapter, dynamicOnly = false) {
  source ??= readFileSync(entry, "utf8")
  const config = ts.readConfigFile("tsconfig.json", ts.sys.readFile)
  const { options, errors } = ts.parseJsonConfigFileContent(config.config, ts.sys, process.cwd())
  const host = ts.createCompilerHost(options)
  const original = host.readFile
  host.readFile = path => resolve(path) === resolve(entry) ? source : original(path)
  const program = ts.createProgram([resolve(entry), resolve("src/rui.d.ts"), resolve("src/rust.d.ts"), ...(adapter ? [resolve(adapter.types)] : [])], options, host)
  const file = program.getSourceFile(resolve(entry))
  const diagnostics = [...errors, ...ts.getPreEmitDiagnostics(program)]
  if (diagnostics.length) throw Error(ts.formatDiagnostics(diagnostics, host))

  const fail = (node, message) => {
    const p = file.getLineAndCharacterOfPosition(node.getStart(file))
    throw Error(`${basename(entry)}:${p.line + 1}:${p.character + 1}: ${message}`)
  }
  const modifiers = (node, kind) => node.modifiers?.some(m => m.kind === kind)
  const app = file.statements.find(n => ts.isFunctionDeclaration(n) && modifiers(n, ts.SyntaxKind.DefaultKeyword))
  const ret = app?.body?.statements.at(-1)
  if (app?.name?.text !== "App" || app.parameters.length || !ret || !ts.isReturnStatement(ret) || !ret.expression)
    fail(app ?? file, "expected export default function App() ending in return (<...>)")
  let root = ret.expression
  while (ts.isParenthesizedExpression(root)) root = root.expression
  const kit = new Set()
  let reactiveParam = ""
  for (const statement of file.statements) {
    if (!ts.isImportDeclaration(statement)) continue
    const id = statement.moduleSpecifier.text
    if (adapter && id === adapter.module) {
      const names = statement.importClause?.namedBindings
      if (!names || !ts.isNamedImports(names) || names.elements.length !== 1 ||
          names.elements[0].propertyName || names.elements[0].name.text !== adapter.tag)
        fail(statement, "expected the named native adapter")
      kit.add(adapter.tag)
      continue
    }
    if (!["rui", "rui-kit", "rust:cart", "rust:monitor"].includes(id)) fail(statement, "unsupported module")
    if (id === "rui") {
      const names = statement.importClause?.namedBindings
      if (!names || !ts.isNamedImports(names) || names.elements.length !== 1 || reactiveParam)
        fail(statement, "expected one named reactive import")
      const item = names.elements[0]
      if ((item.propertyName ?? item.name).text !== "reactive") fail(item, "expected reactive")
      reactiveParam = item.name.text
    }
    if (id === "rui-kit") {
      const names = statement.importClause?.namedBindings
      if (!names || !ts.isNamedImports(names)) fail(statement, "expected named Kit imports")
      for (const item of names.elements) {
        if (item.propertyName || item.name.text !== "Button") fail(item, "only Button is supported")
        kit.add(item.name.text)
      }
    }
  }
  const analyze = dependencyPlan(app, program.getTypeChecker(), reactiveParam)
  const plans = []
  const slots = [], actions = [], schema = [], elements = new Set()
  const literal = (node, text) => {
    if (/[\u0000-\u001f]/.test(text) || !text.isWellFormed()) fail(node, "invalid literal")
    return JSON.stringify(text)
  }
  const expression = n => {
    if (!n || !ts.isJsxExpression(n) || !n.expression || n.dotDotDotToken) fail(n ?? file, "expected an expression")
    return n.expression.getText(file)
  }
  function allocate(code, kind, expr) {
    plans.push(dynamicOnly ? null : analyze(expr))
    schema.push(kind === "flag" ? "f" : "t")
    return slots.push(`() => (${code})`) - 1
  }
  function slot(code, kind, expr) {
    const index = allocate(code, kind, expr)
    return `vm.${kind}(${index})`
  }
  function lower(node) {
    if (!ts.isJsxElement(node) && !ts.isJsxSelfClosingElement(node)) fail(node, "expected a static JSX element")
    elements.add(node)
    const open = node.openingElement ?? node
    const tag = open.tagName.getText(file)
    if (!["div", "text"].includes(tag) && !kit.has(tag)) fail(open, "unsupported element")
    const children = (node.children ?? []).filter(n => !(ts.isJsxText(n) && !n.text.trim()))
    if (adapter && tag === adapter.tag) {
      if (children.length || open.attributes.properties.some(n => !ts.isJsxAttribute(n)))
        fail(open, "native adapter expects plain attributes and no children")
      return adapter.lower(open, {fail, expression, slot, actions})
    }
    const attrs = []
    for (const attr of open.attributes.properties) {
      if (!ts.isJsxAttribute(attr)) fail(attr, "spread attributes are not supported")
      const key = attr.name.getText(file)
      const value = attr.initializer
      if (tag !== "Button" && key === "class") {
        if (!value || !ts.isStringLiteral(value)) fail(attr, "class must be a string literal")
        attrs.push(`class=${literal(value, value.text)}`)
      } else if (tag === "Button" && key === "onClick") {
        const id = actions.push(`(${expression(value)})`) - 1
        attrs.push(`onClick={${adapter?.click ? adapter.click(id) : "State::click("+id+"usize)"}}`)
      } else if (tag === "Button" && key === "disabled") {
        if (adapter?.text) fail(attr, "live buttons currently require static labels and onClick only")
        attrs.push(`disabled={${slot(value ? expression(value) : "true", "flag", value?.expression)}}`)
      } else fail(attr, "unsupported attribute: " + key)
    }
    if (tag === "div") return `<div ${attrs.join(" ")}>${children.map(lower).join("\n")}</div>`
    if (children.length !== 1) fail(node, "expected one text child; use a template literal for mixed content")
    const child = children[0]
    if (tag === "text" && adapter?.text && ts.isJsxExpression(child))
      return adapter.text(child, attrs, {allocate, checker: program.getTypeChecker(), fail})
    if (tag === "Button" && adapter?.text && !ts.isJsxText(child)) fail(child,"live buttons currently require static labels")
    const content = ts.isJsxText(child) ? literal(child, child.text.trim()) : slot(expression(child), "text", child.expression)
    if (tag === "Button") return `<Button ${attrs.join(" ")} label={${content}.to_owned()}/>`
    return `<text ${attrs.join(" ")}>{${content}}</text>`
  }
  const layout = lower(root)
  const replacement = `[[${slots.join(",\n")}], [${actions.join(",\n")}], [${plans.join(",")}]]`
  // Give each App its own reactive factory without a global current instance.
  // The added parameter shadows the named import; TS elides the unused import.
  if (reactiveParam) {
    const local = program.getTypeChecker().getSymbolsInScope(app.body, ts.SymbolFlags.Value)
      .find(sym => sym.name === reactiveParam)?.valueDeclaration
    if (local && local.pos >= app.body.pos && local.end <= app.body.end)
      fail(local, "App local shadows the reactive import; rename it or alias the import")
  }
  const pos = app.parameters.pos
  const logic = source.slice(0, pos) + reactiveParam +
    source.slice(pos, ret.expression.getStart(file)) + replacement + source.slice(ret.expression.end)
  function checkReturn(node) {
    if (ts.isFunctionLike(node)) return
    if (ts.isReturnStatement(node) && node !== ret) fail(node, "early return in App is unsupported")
    ts.forEachChild(node, checkReturn)
  }
  checkReturn(app.body)
  function check(node) {
    if ((ts.isJsxElement(node) || ts.isJsxSelfClosingElement(node) || ts.isJsxFragment(node)) && !elements.has(node))
      fail(node, "nested JSX outside the layout is unsupported")
    if (node.kind === ts.SyntaxKind.AsyncKeyword || ts.isAwaitExpression(node) ||
        node.kind === ts.SyntaxKind.ImportKeyword) fail(node, "async and dynamic imports are unsupported")
    ts.forEachChild(node, check)
  }
  check(file)
  const js = ts.transpileModule(logic, {
    fileName: "App.ts", compilerOptions: { target: options.target, module: options.module }
  }).outputText
  const emitted = ts.createSourceFile("App.js", js, options.target)
  for (const node of emitted.statements) {
    if (ts.isImportDeclaration(node) && node.moduleSpecifier.text === "rui")
      fail(file, "reactive must be used inside App, not at module scope")
  }
  if (js.includes('from "rui-kit"') || js.includes("from 'rui-kit'"))
    fail(file, "Kit components may only be used as JSX elements")
  return { layout, js, schema: schema.join(""), plans }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { layout, js, schema } = compile()
  if (process.env.CARGO_FEATURE_COMPARISON) writeFileSync(join(process.argv[2], "Dynamic.js"), compile(undefined, undefined, undefined, true).js)
  writeFileSync(join(process.argv[2], "slots.txt"), schema)
  writeFileSync(join(process.argv[2], "layout.txt"), layout)
  writeFileSync(join(process.argv[2], "App.js"), js)
}
