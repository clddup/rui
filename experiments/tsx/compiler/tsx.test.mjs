import test from "node:test"
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { compile } from "./tsx.mjs"

const source = readFileSync(new URL("./fixture.txt", import.meta.url), "utf8")

test("JSX and TSX lower to the same native layout; JS has no UI tree", () => {
  const a = compile(source, "src/App.jsx")
  const b = compile(source.replace("const price =", "const price: number ="), "src/App.tsx")
  assert.deepEqual(a, b)
  assert.match(a.layout, /State::click\(0usize\)/)
  assert.match(a.layout, /vm.text\(0\)/)
  assert.match(a.js, /rust:cart/)
  assert.doesNotMatch(a.js, /<div|rui-kit|createElement|jsx-runtime/)
})

test("invalid Rust arguments are rejected before emit", () => {
  assert.throws(() => compile(source.replace("price = 5", 'price = "5"')), /TS2345/)
})

test("unsupported JS-driven layout has a source location", () => {
  assert.throws(() => compile(source.replace('class="flex"', 'class={String(price)}')),
    /App\.[tj]sx:\d+:\d+: class must be a string literal/)
})

test("no arbitrary JSX inside dynamic children", () => {
  assert.throws(() => compile(source.replace("{total(price, state.qty)}", "{<div />}")), /TS\d+/)
})

test("an early return cannot bypass the generated bindings", () => {
  assert.throws(() => compile(source.replace("return <div", "if (price) return [[], []]; return <div")),
    /early return in App/)
})

test("reactive is injected per mount, including an aliased import", () => {
  const {js} = compile(source.replace("{ reactive }", "{ reactive as store }")
    .replace("= reactive(", "= store("), "src/App.jsx")
  assert.match(js, /function App\(store\)/)
  assert.doesNotMatch(js, /from "rui"/)
})

test("a module-level reactive store cannot bind to the first instance", () => {
  assert.throws(() => compile(source.replace("export default function App() {",
    "const leak = reactive({ a: 1 }); export default function App() {")), /inside App/)
})

test("reject a local that would collide with the injected factory", () => {
  const shadow = source.replace("const state = reactive({ qty: 1 })",
    "const reactive = { qty: 1 }; const state = reactive")
  assert.throws(() => compile(shadow), /shadows the reactive import/)
})

import {mount} from "../src/reactive.js"

test("pinned, mixed and conditional reads match pure dynamic tracking across a batch", () => {
  const input = `
    import {reactive} from "rui"
    import {Button} from "rui-kit"
    export default function App() {
      const a = reactive({x:1,y:3,left:true})
      const b = reactive({x:2})
      const key = () => a.left ? a.y : b.x
      return <div>
        <text>{a.x+b.x}</text>
        <text>{a.x+key()}</text>
        <text>{a.left ? a.x : a.y}</text>
        <text>{key()}</text>
        <Button onClick={()=>{a.x++; a.x++; a.left=false; b.x++}}>go</Button>
        <Button onClick={()=>a.y++}>y</Button>
        <Button onClick={()=>b.x++}>b</Button>
      </div>
    }`
  const {js,plans} = compile(input,"src/App.tsx")
  assert.deepEqual(plans, ['[1,a,"x",b,"x"]','[0,a,"x"]','[0,a,"left"]','null'])
  const factory = Function(js.replace("export default function","return function"))()
  const run = dynamic => {
    const seen = []
    const act = mount(factory,i=>seen.push(i),dynamic)
    return [-1,0,1,2].map(id=>[act(id).sort(), seen.splice(0).sort()])
  }
  const result = run(false)
  assert.deepEqual(result,run(true))
  assert.deepEqual(result[1][1],[0,1,2,3])
  assert.deepEqual(result[2][1],[2])
  assert.deepEqual(result[3][1],[0,1,3])
})
test("a static binding cannot write; aliases and computed keys remain dynamic", () => {
  const {plans}=compile(source.replace("{total(price, state.qty)}",'{state["qty"]}'))
  assert.deepEqual(plans,["null"])
  const execute=mount(make=>{
    const s=make({x:1})
    return [[()=>s.x++],[],[[1,s,"x"]]]
  })
  assert.throws(()=>execute(-1),/must not write/)
})

import {desktop} from "./live.mjs"
test("live direct fields bypass JS even with aliases; computed calls stay dynamic", () => {
  const {labels,js,schema}=desktop(`
    import {system as machine} from "rust:monitor"
    export default function App() {
      return <div>
        <text class="w-[50px] h-[24px]">{machine.cpu}</text>
        <text>{machine.memoryMib}</text>
        <text>{machine.loadLevel()}</text>
        <text>{machine.cpu + 1}</text>
      </div>
    }`)
  assert.equal(schema,"tt")
  assert.deepEqual(labels,[
    '(Source::Native("cpu"),Some((50.,24.)))',
    '(Source::Native("memoryMib"),None)',
    '(Source::Script(0),None)',
    '(Source::Script(1),None)'
  ])
  assert.doesNotMatch(js,/memoryMib/)
  assert.match(js,/machine.loadLevel\(\)/)
})
test("live uses symbol identity; unknown geometry falls back to ordinary GPUI layout",()=>{
  const result=desktop(`
    import {reactive} from "rui"
    export default function App() {
      const system=reactive({cpu:1})
      return <text class="w-full h-[24px]">{system.cpu}</text>
    }`)
  assert.deepEqual(result.labels,["(Source::Script(0),None)"])
  assert.deepEqual(result.plans,['[1,system,"cpu"]'])
})
test("typecheck generated Store fields before lowering",()=>{
  assert.throws(()=>desktop(`
    import {system} from "rust:monitor"
    export default function App() {
      system.cpu=1
      return <text>{system.cpu}</text>
    }`),/TS2540/)
})
