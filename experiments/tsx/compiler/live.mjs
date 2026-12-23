import ts from "typescript"
import {pathToFileURL} from "node:url"
import { writeFileSync } from "node:fs"
import { join } from "node:path"
import { compile } from "./tsx.mjs"

// Native labels have stable entity identities. Let GPUI cache only when the
// layout can reserve an explicit, invariant rectangle independent of text.
export function desktop(source, entry = "desktop/Monitor.tsx") {
  const labels = [], events = []
  const adapter = {
    module: "desktop:records", tag: "Records", types: "desktop/records.d.ts",
    lower(open, {fail}) {
      if (open.attributes.properties.length) fail(open,"unexpected records prop")
      return "<Records data={props.model.list.clone()}/>"
    },
    click(i) { events.push(i);return "props.click"+i },
    text(child, attrs, {allocate,checker,fail}) {
      const n = child.expression
      if (!n) fail(child,"expected a binding")
      let native
      if (ts.isPropertyAccessExpression(n) && ts.isIdentifier(n.expression)) {
        const spec = checker.getSymbolAtLocation(n.expression)?.declarations?.[0]
        if (spec && ts.isImportSpecifier(spec) &&
            (spec.propertyName ?? spec.name).text === "system" &&
            spec.parent.parent.parent.moduleSpecifier.text === "rust:monitor" &&
            ts.isPropertySignature(checker.getSymbolAtLocation(n.name)?.declarations?.[0] ?? {})) {
          native=n.name.text
        }
      }
      const id=labels.length
      const css=attrs.join(" ")
      const classes = /^class="([^"]+)"$/.exec(css)?.[1].split(/\s+/) ?? []
      const fixed = classes.every(c=>/^(?:[wh]-\[\d+px\]|font-bold|text-\[#[0-9a-fA-F]+\])$/.test(c))
      function dimension(key) {
        const tokens = classes.filter(c=>c.startsWith(key+"-"))
        return fixed && tokens.length === 1 ? Number(tokens[0].slice(3,-3)) : 0
      }
      const width=dimension("w"), height=dimension("h")
      const size = width && height ? "Some(("+width+".,"+height+".))" : "None"
      const src = native ? 'Source::Native("'+native+'")' : 'Source::Script('+allocate(n.getText(), "text", n)+')'
      labels.push("("+src+","+size+")")
      const node='<NativeLabel data={props.model.labels[' + id + '].clone()}/>'
      return css ? '<div '+css+'>'+node+'</div>' : node
    }
  }
  const result=compile(source,entry,adapter)
  return {...result, labels,events}
}
const out=process.argv[2]
if (out && process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const {layout,js,schema,labels,events}=desktop()
  writeFileSync(join(out,"props.txt"),events.map(i=>"pub click"+i+":rui::Callback,").join(""))
  writeFileSync(join(out,"init.rs"),"app::Props{"+events.map(i=>"click"+i+":model.callback("+i+"),").join("")+"model}")
  for (const [name,text] of Object.entries({"monitor.txt":layout,"monitor.js":js,"monitor.slots":schema,"labels.rs":"&["+labels.join(",")+"]"}))
    writeFileSync(join(out,name),text)
}
