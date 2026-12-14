using System.Globalization;
using System.Runtime.CompilerServices;
using System.Text.RegularExpressions;
using System.Xml.Linq;
using Copiera.Core;
using Copiera.Presentation;

namespace Copiera.Presentation.Tests;

public sealed partial class LocalizationTests
{
    [Theory]
    [InlineData("en", 0, "Other")]
    [InlineData("en", 1, "One")]
    [InlineData("en", 2, "Other")]
    [InlineData("fr", 0, "One")]
    [InlineData("fr", 1, "One")]
    [InlineData("fr", 2, "Other")]
    [InlineData("ru", 0, "Many")]
    [InlineData("ru", 1, "One")]
    [InlineData("ru", 2, "Few")]
    [InlineData("ru", 4, "Few")]
    [InlineData("ru", 5, "Many")]
    [InlineData("ru", 11, "Many")]
    [InlineData("ru", 12, "Many")]
    [InlineData("ru", 14, "Many")]
    [InlineData("ru", 21, "One")]
    [InlineData("ru", 22, "Few")]
    [InlineData("ru", 111, "Many")]
    [InlineData("ru", 1_001, "One")]
    [InlineData("ru", 5_000, "Many")]
    public void Plural_categories_follow_CLDR(string language, long count, string expected) =>
        Assert.Equal(expected, PluralRules.Select(CultureInfo.GetCultureInfo(language), count));

    [Fact]
    public void Plural_uses_the_form_for_the_count_and_falls_back_to_other()
    {
        ILocalizer text = new DictionaryLocalizer(new()
        {
            ["Days_One"] = "{0} день",
            ["Days_Few"] = "{0} дня",
            ["Days_Other"] = "{0} дн.",
        });
        var previous = CultureInfo.CurrentUICulture;
        try
        {
            CultureInfo.CurrentUICulture = CultureInfo.GetCultureInfo("ru-RU");
            Assert.Equal("21 день", text.Plural("Days", 21));
            Assert.Equal("3 дня", text.Plural("Days", 3));
            Assert.Equal("7 дн.", text.Plural("Days", 7)); // no _Many in this table
        }
        finally
        {
            CultureInfo.CurrentUICulture = previous;
        }
    }

    [Fact]
    public void Input_problems_have_their_own_messages()
    {
        var text = new KeyLocalizer();
        var taken = new CopieraException.InvalidInput(new InputProblem.KeywordTaken("addr", "Address"));
        Assert.Equal("Error_Input_KeywordTaken(addr,Address)", Formatting.Describe(taken, text));
        Assert.Equal("Error_Input_WebDavUrl", Formatting.Describe(new CopieraException.InvalidInput(new InputProblem.WebDavUrl()), text));
    }

    /// <summary>
    /// Every language has the same strings as English with the same placeholders, plus the
    /// plural forms its rules need.
    /// </summary>
    [Theory]
    [InlineData("fr")]
    [InlineData("ru")]
    public void Translations_match_English(string language)
    {
        var english = Load("en-US");
        var translated = Load(language);
        var culture = CultureInfo.GetCultureInfo(language);
        var pluralBases = english.Keys.Where(k => k.EndsWith("_Other", StringComparison.Ordinal)).Select(k => k[..^"_Other".Length]).ToHashSet();

        foreach (var (key, value) in english)
        {
            if (PluralBase(key) is { } plural && pluralBases.Contains(plural))
            {
                continue;
            }

            Assert.True(translated.ContainsKey(key), $"{language} is missing {key}");
            Assert.Equal(Placeholders(value), Placeholders(translated[key]));
        }

        foreach (var plural in pluralBases)
        {
            var needed = Enumerable.Range(0, 200).Select(n => PluralRules.Select(culture, n)).Append("Other").Distinct();
            foreach (var form in needed)
            {
                Assert.True(translated.ContainsKey($"{plural}_{form}"), $"{language} is missing {plural}_{form}");
                Assert.Equal(Placeholders(english[$"{plural}_Other"]), Placeholders(translated[$"{plural}_{form}"]));
            }
        }

        var unknown = translated.Keys.Where(k => !english.ContainsKey(k) && !(PluralBase(k) is { } p && pluralBases.Contains(p)));
        Assert.Empty(unknown);
    }

    private static string? PluralBase(string key)
    {
        var cut = key.LastIndexOf('_');
        return cut > 0 && key[(cut + 1)..] is "One" or "Few" or "Many" or "Other" ? key[..cut] : null;
    }

    private static string[] Placeholders(string value) =>
        [.. PlaceholderPattern().Matches(value).Select(m => m.Value).Order(StringComparer.Ordinal)];

    private static Dictionary<string, string> Load(string language, [CallerFilePath] string testFile = "")
    {
        var path = Path.Combine(Path.GetDirectoryName(testFile)!, "..", "Copiera", "Strings", language, "Resources.resw");
        return XDocument.Load(path).Root!.Elements("data")
            .ToDictionary(d => (string)d.Attribute("name")!, d => (string?)d.Element("value") ?? "");
    }

    [GeneratedRegex(@"\{\{?\w+(:\w+)?\}\}?|\t")]
    private static partial Regex PlaceholderPattern();

    private sealed class DictionaryLocalizer(Dictionary<string, string> strings) : ILocalizer
    {
        public string Get(string key) => strings.GetValueOrDefault(key, key);
    }
}
