((field, method, invoke) => {
  let reading = 0
  function value(id) {
    reading |= 1 << id
    return field(id)
  }
  function call(id) {
    const [result, readMask] = method(id)
    reading |= readMask
    return result
  }
  const state = Object.create(null)
  /* ACCESSORS */
  Object.freeze(state)
  /* LOCALS */
  const bindings = [/* BINDINGS */]
  const deps = bindings.map(() => -1)
  return (event, mask) => {
    if (event >= 0) mask = invoke(event)
    const patch = []
    for (let i = 0; i < bindings.length; i++) {
      if (!(deps[i] & mask)) continue
      reading = 0
      const result = String(bindings[i]())
      deps[i] = reading
      patch.push([i, result, reading])
    }
    return patch
  }
})
