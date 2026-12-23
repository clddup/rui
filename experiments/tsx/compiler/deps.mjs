import ts from "typescript"

// Only immutable, directly constructed proxies in the App scope may be pinned.
// Never guess through aliases, arbitrary calls, optional access or lazy branches.
export function dependencyPlan(app, checker, reactiveName) {
  const stores = new Map()
  for (const statement of app.body.statements) {
    if (!ts.isVariableStatement(statement) || !(statement.declarationList.flags & ts.NodeFlags.Const)) continue
    for (const d of statement.declarationList.declarations) {
      const call = d.initializer
      if (!ts.isIdentifier(d.name) || !call || !ts.isCallExpression(call) ||
          !ts.isIdentifier(call.expression) || call.expression.text !== reactiveName) continue
      const literal = call.arguments[0]
      if (!literal || !ts.isObjectLiteralExpression(literal)) continue
      const keys = new Set()
      for (const p of literal.properties) {
        if (ts.isPropertyAssignment(p) && ts.isIdentifier(p.name) &&
            p.name.text !== "__proto__") keys.add(p.name.text)
      }
      stores.set(checker.getSymbolAtLocation(d.name), keys)
    }
  }

  return function analyze(node) {
    const fields = new Set()
    function visit(n) {
      if (ts.isParenthesizedExpression(n) || ts.isAsExpression(n) ||
          ts.isNonNullExpression(n)) return visit(n.expression)
      if (ts.isLiteralExpression(n) || [ts.SyntaxKind.TrueKeyword, ts.SyntaxKind.FalseKeyword,
        ts.SyntaxKind.NullKeyword].includes(n.kind)) return true
      if (ts.isPropertyAccessExpression(n) && !n.questionDotToken && ts.isIdentifier(n.expression) &&
          stores.get(checker.getSymbolAtLocation(n.expression))?.has(n.name.text)) {
        fields.add(n.expression.text + "," + JSON.stringify(n.name.text))
        return true
      }
      if (ts.isPrefixUnaryExpression(n) && [ts.SyntaxKind.ExclamationToken,
          ts.SyntaxKind.MinusToken, ts.SyntaxKind.PlusToken, ts.SyntaxKind.TildeToken].includes(n.operator))
        return visit(n.operand)
      if (ts.isTemplateExpression(n)) return n.templateSpans.map(s => visit(s.expression)).every(Boolean)
      if (ts.isConditionalExpression(n)) {
        const known = visit(n.condition)
        return known && ts.isLiteralExpression(n.whenTrue) && ts.isLiteralExpression(n.whenFalse)
      }
      if (ts.isBinaryExpression(n)) {
        const op = n.operatorToken.kind
        if (op >= ts.SyntaxKind.FirstAssignment && op <= ts.SyntaxKind.LastAssignment) return false
        const left = visit(n.left)
        if ([ts.SyntaxKind.AmpersandAmpersandToken, ts.SyntaxKind.BarBarToken,
             ts.SyntaxKind.QuestionQuestionToken].includes(op)) return false
        const right = visit(n.right)
        return left && right
      }
      if (ts.isCallExpression(n) && !ts.isOptionalChain(n)) {
        for (const arg of n.arguments) visit(arg)
      }
      return false
    }
    const complete = node && visit(node)
    return fields.size ? '[' + [Number(complete), ...fields].join(',') + ']' : 'null'
  }
}
