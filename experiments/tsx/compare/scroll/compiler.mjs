import { compile } from "../../compiler/tsx.mjs"
import { writeFileSync } from "node:fs"
import { join } from "node:path"

// Benchmark-only adapter to the existing Rust table. No row data in JS.
const fixture = {
  types: "compare/scroll/fixture.d.ts",
  module: "scroll:fixture",
  tag: "Records",
  lower(open, {fail, expression, slot, actions}) {
    const {value, onChange} = Object.fromEntries(open.attributes.properties.map(
      attr => [attr.name.getText(), expression(attr.initializer)]))
    if (!value || !onChange) fail(open, "expected value and onChange")
    const index = actions.push("(" + onChange + ")") - 1
    return '<Table rows={props.rows.clone()} headers={crate::headers()} height={512.} value={' +
      slot(value, "text") + '.to_owned()} onChange={State::select(' + index + 'usize)}/>'
  }
}
const {layout,js,schema} = compile(undefined, "compare/scroll/App.tsx", fixture)
for (const [name, data] of Object.entries({"scroll.txt":layout,"scroll.js":js,"scroll.slots":schema}))
  writeFileSync(join(process.argv[2], name), data)

// Independent TSX row factory: unlike the static shell above, an actual JS
// component executes on every GPUI row request (including measurements).
import ts from "typescript"
const options = { target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext,
  lib: ["lib.es2022.d.ts"], types: [], jsx: ts.JsxEmit.React, jsxFactory: "h",
  strict: true, noEmitOnError: true, outDir: process.argv[2] }
const program = ts.createProgram(["compare/records/Rows.tsx"], options)
const result = program.emit()
if (result.emitSkipped) throw Error(ts.formatDiagnostics(result.diagnostics, ts.createCompilerHost(options)))
