// Static edges live for one mount. Dynamic edges are replaced on every read;
// neither subscription holds a JS callback or another window's state.
const scalar = v => ["number", "boolean", "string"].includes(typeof v)

function subscribers(map, key) {
  let set = map.get(key)
  if (!set) map.set(key, set = new Set())
  return set
}

function reactive(owner, initial) {
  if (Array.isArray(initial) || !Object.values(initial).every(scalar))
    throw TypeError("expected flat scalar state")
  const listeners = new Map()
  const proxy = new Proxy({ ...initial }, {
    get(obj, key) {
      const slot = owner.current
      if (slot?.sources && Object.hasOwn(obj, key)) {
        const set = subscribers(listeners, key)
        if (!slot.fixed?.has(set)) {
          set.add(slot.index)
          slot.sources.add(set)
        }
      }
      return obj[key]
    },
    set(obj, key, value) {
      if (owner.current) throw Error("binding expressions must not write state")
      if (!Object.hasOwn(obj, key) || !scalar(value)) throw TypeError("invalid state write")
      if (!Object.is(obj[key], value)) {
        obj[key] = value
        for (const slot of listeners.get(key) ?? []) owner.dirty.add(slot)
      }
      return true
    },
    deleteProperty() { throw Error("cannot delete state fields") },
    defineProperty() { throw Error("cannot redefine state fields") }
  })
  owner.stores.set(proxy,listeners)
  return proxy
}

export function mount(component, trace, dynamicOnly = false) {
  const owner = { current: null, dirty: new Set(), stores: new WeakMap() }
  const [bindings, actions, plans] = component(initial => reactive(owner, initial))
  const slots = bindings.map((read, index) => {
    owner.dirty.add(index)
    const plan = dynamicOnly ? null : plans?.[index]
    const sources = plan?.[0] ? null : new Set()
    const fixed = plan && sources ? new Set() : null
    if (plan) for (let i=1;i<plan.length;i+=2) {
      const set = subscribers(owner.stores.get(plan[i]),plan[i+1])
      set.add(index)
      fixed?.add(set)
    }
    return { index, read, sources, fixed }
  })
  return (id, payload) => {
    if (id === -2) {
      for (const index of payload) owner.dirty.add(index)
    } else if (id !== -1) {
      const result = payload === undefined ? actions[id]() : actions[id](payload)
      if (typeof result?.then === "function") throw Error("async events are not supported")
    }
    const changes = []
    for (const index of owner.dirty) {
      const slot = slots[index]
      if (slot.sources) {
        for (const source of slot.sources) source.delete(index)
        slot.sources.clear()
      }
      owner.current = slot
      try {
        trace?.(index)
        const next = slot.read()
        if (!scalar(next)) throw TypeError("expected a scalar binding")
        if (!Object.is(slot.value, next)) {
          slot.value = next
          changes.push([index, typeof next === "boolean" ? next : String(next)])
        }
      } finally {
        owner.current = null
      }
    }
    owner.dirty.clear()
    return changes
  }
}
