using System.Globalization;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Copiera;

/// <summary>Small conversions used from x:Bind function bindings in XAML.</summary>
public static class Bind
{
    private static readonly FontFamily Code = new("Cascadia Mono, Consolas");

    public static Visibility Visible(bool value) => value ? Visibility.Visible : Visibility.Collapsed;

    public static Visibility Collapsed(bool value) => value ? Visibility.Collapsed : Visibility.Visible;

    public static Visibility VisibleAll(bool first, bool second) => Visible(first && second);

    public static Visibility VisibleIf(string? value) => string.IsNullOrEmpty(value) ? Visibility.Collapsed : Visibility.Visible;

    public static bool HasText(string? value) => !string.IsNullOrEmpty(value);

    public static bool Not(bool value) => !value;

    public static FontFamily Font(bool code) => code ? Code : FontFamily.XamlAutoFontFamily;

    public static double BodySize(bool code) => code ? 12 : 14;

    /// <summary>The first non-empty line, for one-line previews.</summary>
    public static string FirstLine(string text)
    {
        var line = text.AsSpan().TrimStart();
        var end = line.IndexOfAny('\r', '\n');
        return (end < 0 ? line : line[..end]).ToString();
    }

    /// <summary>A thumbnail decoded at card size, so large screenshots do not cost full-size memory.</summary>
    public static ImageSource? Image(string? path) =>
        string.IsNullOrEmpty(path) ? null : new BitmapImage(new Uri(path)) { DecodePixelWidth = 464, DecodePixelType = DecodePixelType.Logical };

    /// <summary>#RGB, #RRGGBB or #RRGGBBAA as a brush.</summary>
    public static Brush Swatch(string? hex)
    {
        if (string.IsNullOrEmpty(hex) || hex[0] != '#')
        {
            return new SolidColorBrush(Colors.Transparent);
        }
        var digits = hex[1..];
        if (digits.Length == 3)
        {
            digits = string.Concat(digits.Select(c => $"{c}{c}"));
        }
        if (!uint.TryParse(digits, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out var value))
        {
            return new SolidColorBrush(Colors.Transparent);
        }
        var (r, g, b, a) = digits.Length switch
        {
            8 => ((byte)(value >> 24), (byte)(value >> 16), (byte)(value >> 8), (byte)value),
            _ => ((byte)(value >> 16), (byte)(value >> 8), (byte)value, (byte)255),
        };
        return new SolidColorBrush(Windows.UI.Color.FromArgb(a, r, g, b));
    }
}
