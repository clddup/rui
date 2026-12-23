((read, invoke, schedule) => {
  // Only accessors and slot metadata live in JS, never a copy of State.
  const state = Object.create(null)
  /* ACCESSORS */
  Object.freeze(state)
  const bindings = [/* BINDINGS */]
  const actions = [/* ACTIONS */]
  if (schedule) {
    // The conservative masks are known for this .rui subset. Only IDs
    // cross the VM boundary. Both formatting and values stay in Rust.
    const masks = [/* MASKS */]
    return (event, mask) => {
      if (event >= 0) mask = actions[event]()
      let slots = 0
      for (let i = 0; i < masks.length; i++)
        if (masks[i] & mask) slots |= 1 << i
      return slots
    }
  }
  const deps = bindings.map(() => -1)
  let current
  return (event, mask) => {
    if (event >= 0) mask = actions[event]()
    const patch = []
    for (let i = 0; i < bindings.length; i++) {
      if ((deps[i] & mask) === 0) continue
      current = i
      deps[i] = 0
      patch.push([i, bindings[i]()])
    }
    return patch
  }
})
