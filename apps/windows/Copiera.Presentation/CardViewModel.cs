using Copiera.Core;

namespace Copiera.Presentation;

/// <summary>One history card, with everything the template shows precomputed.</summary>
public sealed class CardViewModel(ClipCard card, ILocalizer text, DateTimeOffset now)
{
    public ClipCard Card { get; } = card;

    public string Id => Card.Id;

    public bool IsPinned => Card.Pinned;

    public bool IsSensitive => Card.Sensitive is not null;

    /// <summary>Encrypted: copying or revealing needs the passcode.</summary>
    public bool IsLocked => Card.Locked;

    public bool IsImage => Card.Category == Category.Image && !IsSensitive;

    public bool IsColor => Card.Category == Category.Color && !IsSensitive && Card.ColorHex is not null;

    public bool IsCode => Card.Category == Category.Code && !IsSensitive;

    public bool IsText => !IsImage && !IsColor;

    /// <summary>Segoe Fluent Icons glyph for the header.</summary>
    public string Glyph => IsSensitive ? Glyphs.Lock : Glyphs.For(Card.Category);

    public string Label => Card.Sensitive is { } kind ? text.Get($"Sensitive_{kind}") : text.Get($"Category_{Card.Category}");

    /// <summary>Main text: the user's title, the (masked) preview, or file names.</summary>
    public string Body => IsSensitive
        ? Card.Preview
        : Card.Title ?? (Card.Category == Category.File && Card.FileNames.Length > 0 ? string.Join(Environment.NewLine, Card.FileNames) : Card.Preview);

    public string? Hint => IsSensitive ? Card.SensitiveHint : Card.Category == Category.Link ? Card.LinkHost : null;

    public bool HasHint => !string.IsNullOrEmpty(Hint);

    public string? ThumbnailPath => Card.ThumbnailPath ?? Card.ImagePath;

    public string? ColorHex => Card.ColorHex;

    public string Footer { get; } = string.Join(" · ", new[] { Formatting.RelativeTime(card.LastUsedAt, now, text), card.SourceAppName }
        .Where(part => !string.IsNullOrEmpty(part)));

    /// <summary>Screen-reader summary. Never contains sensitive content.</summary>
    public string AccessibleName => string.Join(", ", new[] { Label, IsSensitive ? Hint : Body, Footer, IsPinned ? text.Get("Pinned") : null }
        .Where(part => !string.IsNullOrEmpty(part)));
}

public static class Glyphs
{
    public const string Lock = "";
    public const string Pin = "";

    public static string For(Category category) => category switch
    {
        Category.Link => "",
        Category.Code => "",
        Category.Color => "",
        Category.Email => "",
        Category.Phone => "",
        Category.Image => "",
        Category.File => "",
        _ => "",
    };
}

public static class Formatting
{
    /// <summary>"Just now", "5 min ago", "Yesterday", or a short date.</summary>
    public static string RelativeTime(long epochMs, DateTimeOffset now, ILocalizer text)
    {
        var then = DateTimeOffset.FromUnixTimeMilliseconds(epochMs).ToLocalTime();
        var elapsed = now - then;
        return elapsed switch
        {
            { TotalMinutes: < 1 } => text.Get("Time_JustNow"),
            { TotalHours: < 1 } => text.Format("Time_Minutes", (int)elapsed.TotalMinutes),
            { TotalDays: < 1 } when then.Date == now.ToLocalTime().Date => text.Format("Time_Hours", (int)elapsed.TotalHours),
            _ when then.Date == now.ToLocalTime().Date.AddDays(-1) => text.Get("Time_Yesterday"),
            { TotalDays: < 7 } => then.ToString("dddd", System.Globalization.CultureInfo.CurrentCulture),
            _ => then.ToString("d", System.Globalization.CultureInfo.CurrentCulture),
        };
    }

    /// <summary>A message for the user from a core error.</summary>
    public static string Describe(CopieraException error, ILocalizer text) => error switch
    {
        CopieraException.VaultLocked => text.Get("Error_Locked"),
        CopieraException.VaultNotSetUp => text.Get("Error_NoPasscode"),
        CopieraException.WrongPasscode { retryAfterSecs: > 0 } e => text.Format("Error_RateLimited", e.retryAfterSecs),
        CopieraException.WrongPasscode => text.Get("Error_WrongPasscode"),
        CopieraException.RateLimited e => text.Format("Error_RateLimited", e.retryAfterSecs),
        CopieraException.WeakPasscode => text.Get("Error_WeakPasscode"),
        CopieraException.WrongSyncPassphrase => text.Get("Error_WrongSyncPassphrase"),
        CopieraException.SyncPassphraseRequired => text.Get("Error_SyncPassphraseRequired"),
        CopieraException.SyncNotConfigured => text.Get("Error_SyncOff"),
        CopieraException.Network e => text.Format("Error_Network", e.reason),
        CopieraException.NotFound => text.Get("Error_NotFound"),
        CopieraException.DeviceKeyInvalid => text.Get("Error_HelloReset"),
        CopieraException.InvalidInput e => Describe(e.problem, text),
        CopieraException.Internal e => e.reason,
        _ => error.Message,
    };

    public static string Describe(InputProblem problem, ILocalizer text) => problem switch
    {
        InputProblem.Shortcut => text.Get("Error_Input_Shortcut"),
        InputProblem.NotText => text.Get("Error_Input_NotText"),
        InputProblem.VaultAlreadySetUp => text.Get("Error_Input_VaultAlreadySetUp"),
        InputProblem.EmptySnippet => text.Get("Error_Input_EmptySnippet"),
        InputProblem.KeywordHasSpaces => text.Get("Error_Input_KeywordSpaces"),
        InputProblem.KeywordTaken taken => text.Format("Error_Input_KeywordTaken", taken.Keyword, taken.Snippet),
        InputProblem.WebDavUrl => text.Get("Error_Input_WebDavUrl"),
        InputProblem.UnsafePath => text.Get("Error_Input_UnsafePath"),
        InputProblem.SecretStore => text.Get("Error_Input_SecretStore"),
        _ => problem.ToString(),
    };
}
