using Copiera.Core;

namespace Copiera.Presentation;

/// <summary>Filter chips above the cards.</summary>
public enum HistoryFilter
{
    All,
    Pinned,
    Text,
    Links,
    Code,
    Images,
    Files,
    Colors,
    Sensitive,
}

public static class HistoryFilterExtensions
{
    public static HistoryQuery ToQuery(this HistoryFilter filter, string search, uint limit, PageCursor? after = null) => new(
        Search: string.IsNullOrWhiteSpace(search) ? null : search.Trim(),
        Categories: filter switch
        {
            HistoryFilter.Text => [Category.Text, Category.Email, Category.Phone],
            HistoryFilter.Links => [Category.Link],
            HistoryFilter.Code => [Category.Code],
            HistoryFilter.Images => [Category.Image],
            HistoryFilter.Files => [Category.File],
            HistoryFilter.Colors => [Category.Color],
            _ => [],
        },
        PinnedOnly: filter == HistoryFilter.Pinned,
        SensitiveOnly: filter == HistoryFilter.Sensitive,
        Limit: limit,
        After: after);

    public static string LabelKey(this HistoryFilter filter) => $"Filter_{filter}";
}
