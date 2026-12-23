// Probe only: classic JSX factory for fixed-schema text rows. Native layout,
// hit testing and accessibility stay in Kit. No full-table serialization.
declare global {
  namespace JSX {
    type Element = string | string[]
    interface IntrinsicElements { row: { id: string }; cell: {} }
  }
}
type RecordData = { readonly id: string, readonly source: string, batch: string }
function h(tag: string | ((p: any) => JSX.Element), props: any, ...children: JSX.Element[]) {
  if (typeof tag === "function") return tag(props)
  if (tag === "cell") return children[0]
  if (tag === "row") return [props.id, ...children]
  throw Error("unsupported tag")
}
function RecordRow({ item }: { item: RecordData }) {
  return <row id={item.id}>
    <cell>{item.id}</cell><cell>{item.source}</cell><cell>{item.batch}</cell>
  </row>
}

export function createRows(n: number) {
  // Reactive records with one viewport subscriber. Array length and keys
  // are fixed. Order changes invalidate the viewport as a unit.
  const visible = new Set<RecordData>()
  let tracking = false, dirty = false
  const handler: ProxyHandler<RecordData> = {
    get(target, key: keyof RecordData) {
      if (tracking) visible.add(target)
      return target[key]
    },
    set(target, key, value) {
      if (key !== "batch" || typeof value !== "string") throw Error("invalid write")
      if (target.batch !== value) {
        target.batch = value
        if (visible.has(target)) dirty = true
      }
      return true
    }
  }
  const byId = new Map<string, number>()
  const rows = Array.from({ length: n }, (_, i) => {
    const id = "R-" + String(i + 1).padStart(5,"0")
    if (byId.has(id)) throw Error("duplicate")
    byId.set(id, i)
    return new Proxy<RecordData>({
      id, source: ["设计","工程","支持"][(i+1)%3],
      batch: "批次 " + String(Math.ceil((i+1)/100)).padStart(3,"0")
    }, handler)
  })
  let order: number[] | undefined, inverse: number[] | undefined
  const row = (i: number) => rows[order ? order[i] : i]
  const position = (id: string) => {
    const i = byId.get(id)!
    return inverse ? inverse[i] : i
  }
  let renders = 0
  return function run(op: string, start: number, end: number, key: string) {
    switch (op) {
      case "range": {
        // The GPUI measurement calls are not a new viewport.
        const result = []
        tracking = end-start > 1
        if (tracking) visible.clear()
        try {
          for (let i=start; i<end; ++i) {
            result.push(<RecordRow item={row(i)} />)
            renders++
          }
        } finally { tracking = false }
        return result
      }
      case "renders": return renders
      case "position": return position(key)
      case "signature": {
        let h = 0
        for (let i=0; i<(order?.length ?? n); ++i) {
          const id = row(i).id
          if (position(id) !== i) throw Error("bad inverse")
          h = (Math.imul(h,31) + Number(id.slice(2))) >>> 0
        }
        return (h ^ Number(row(0).batch.slice(3))) >>> 0
      }
      case "filter":
      case "sort": {
        if (order) throw Error("expected unmodified order")
        const indices: number[] = []
        if (op === "filter") {
          for (let i=0; i<n; ++i) if (rows[i].source === "工程") indices.push(i)
        } else {
          for (let i=0; i<n; ++i) indices.push(i)
          indices.sort((a,b) => {
            const x=rows[a].source, y=rows[b].source
            return x===y ? 0 : x<y ? -1 : 1
          })
        }
        const positions = new Array<number>(n).fill(-1)
        for (let i=0; i<indices.length; ++i) positions[indices[i]]=i
        order=indices
        inverse=positions
        dirty=true
        break
      }
      case "reset":
        order=inverse=undefined
        dirty=true
        break
      case "edit":
      case "undo":
        rows[byId.get("R-00001")!].batch = op==="edit" ? "批次 999" : "批次 001"
        break
      default: throw Error("unknown operation")
    }
    if (!dirty) throw Error("no viewport invalidation")
    dirty=false
    return order?.length ?? n
  }
}
