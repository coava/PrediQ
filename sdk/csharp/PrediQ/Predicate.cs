using System.Linq.Expressions;
using System.Reflection;

namespace PrediQ;

// Only lower operations whose semantics are shared with the portable tree.
// Captured fields are read as data. Never invoke arbitrary methods during translation.
internal sealed record Predicate(object? Tree, Func<ElementView,bool> Local, ProjectionRule? Rule = null, object? Prefix = null, Func<ElementView,bool>? Filter = null)
{
    internal static Predicate From(Expression<Func<ElementView,bool>> expr) =>
        new(Lower(expr.Body, expr.Parameters[0]), expr.Compile());

    private static object? Lower(Expression node, ParameterExpression current)
    {
        if (node is BinaryExpression b)
        {
            if (b.NodeType is ExpressionType.Equal or ExpressionType.NotEqual
                && b.Left is MethodCallExpression attr && attr.Object == current
                && attr.Method.Name == nameof(ElementView.Attr)
                && attr.Arguments[0] is ConstantExpression { Value: string name }
                && b.Right is ConstantExpression rhs)
            {
                object right = rhs.Value == null ? new { type = "null" } : new { type = "string", value = rhs.Value };
                var eq = new { op = "eq", left = new { field = "attr", name }, right };
                return b.NodeType == ExpressionType.Equal ? eq : new { op = "not", arg = eq };
            }
            if (b.NodeType is ExpressionType.AndAlso or ExpressionType.OrElse)
            {
                var a = Lower(b.Left, current);
                var c = Lower(b.Right, current);
                if (a == null || c == null) return null;
                return new { op = b.NodeType == ExpressionType.AndAlso ? "and" : "or", args = new[] { a, c } };
            }
            if (b.NodeType == ExpressionType.Equal && b.Left.Type == typeof(string)
                && b.Left is MemberExpression m && m.Expression == current
                && m.Member.Name is "Tag" or "Text" or "Value")
            {
                var value = b.Right switch {
                    ConstantExpression literal => literal.Value as string,
                    MemberExpression { Expression: ConstantExpression closure, Member: FieldInfo field }
                        => field.GetValue(closure.Value) as string,
                    _ => null
                };
                if (value is null) return null;
                return new { op = "eq", left = new { field = m.Member.Name.ToLowerInvariant() },
                    right = new { type = "string", value } };
            }
        }
        if (node is MemberExpression flag && flag.Expression == current &&
            flag.Member.Name is "IsVisible" or "IsEnabled")
            return new { op = "eq", left = new { field = flag.Member.Name == "IsVisible" ? "visible" : "enabled" },
                right = new { type = "boolean", value = true } };
        if (node is MethodCallExpression call && call.Method.DeclaringType == typeof(Enumerable)
            && call.Method.Name == "Any" && call.Arguments.Count == 2
            && call.Arguments[0] is MemberExpression rel && rel.Expression == current
            && rel.Member.Name is "Cells" or "Children" or "Ancestors"
            && call.Arguments[1] is LambdaExpression child)
        {
            var predicate = Lower(child.Body, child.Parameters[0]);
            if (predicate != null)
                return new { op = "any", relation = rel.Member.Name.ToLowerInvariant(), predicate };
        }
        return null;
    }
}
