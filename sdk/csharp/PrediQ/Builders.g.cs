// Generated from protocol/query-v1.schema.json by crates/prediq/build.rs.
namespace PrediQ;

public sealed partial class Query
{
    public Query Parent(Query query) => Related("parent", query, e => e.Parent is { } item ? new[] { item } : []);
    public Query HasChild(Query query) => Related("children", query, e => e.Children);
    public Query Inside(Query query) => Related("ancestors", query, e => e.Ancestors);
    public Query Has(Query query) => Related("descendants", query, e => e.Descendants);
    public Query PrecededBy(Query query) => Related("previous_siblings", query, e => e.PreviousSiblings);
    public Query FollowedBy(Query query) => Related("next_siblings", query, e => e.NextSiblings);
    public Query InRow(Query query) => Related("row", query, e => e.Row is { } item ? new[] { item } : []);
    public Query HasCell(Query query) => Related("cells", query, e => e.Cells);
    public Query FirstAfter(Query query) => Related("first_after", query, e => e.PreviousThroughSameTag);
    public Query Text(string value) => Equal(Field.Text, value);
    public Query TextContains(string value) => Contains(Field.Text, value);
    public Query Id(string value) => Equal(Field.Attr("id"), value);
    public Query ClassContains(string value) => Contains(Field.Attr("class"), value);
    public Query Enabled() => Equal(Field.Enabled, true);
    public Query Visible() => Equal(Field.Visible, true);
    public Query NthChild(uint n) => Equal(Field.ChildIndex, (long)n);
    public Query NthOfType(uint n) => Equal(Field.TypeIndex, (long)n);
}
