using System.Globalization;

namespace Copiera.Presentation;

/// <summary>
/// CLDR plural categories for whole numbers, for the languages Copiera ships
/// (https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html).
/// Add a language here when its rules differ from English.
/// </summary>
public static class PluralRules
{
    public const string One = "One";
    public const string Few = "Few";
    public const string Many = "Many";
    public const string Other = "Other";

    public static string Select(CultureInfo culture, long count)
    {
        var n = Math.Abs(count);
        switch (culture.TwoLetterISOLanguageName)
        {
            case "ru" or "uk" or "be":
                var mod10 = n % 10;
                var mod100 = n % 100;
                if (mod10 == 1 && mod100 != 11)
                {
                    return One;
                }

                return (mod10 is >= 2 and <= 4) && (mod100 is < 12 or > 14) ? Few : Many;
            case "fr":
                return n is 0 or 1 ? One : Other; // 0 is singular in French
            default:
                return n == 1 ? One : Other;
        }
    }
}
