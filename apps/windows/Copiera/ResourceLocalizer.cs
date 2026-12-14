using Copiera.Presentation;
using Microsoft.Windows.ApplicationModel.Resources;

namespace Copiera;

/// <summary>Strings from Strings/&lt;language&gt;/Resources.resw (MRT Core).</summary>
internal sealed class ResourceLocalizer : ILocalizer
{
    private readonly ResourceLoader _loader = new();

    /// <summary>The string for the user's language, else English, else the key itself.</summary>
    public string Get(string key)
    {
        try
        {
            var value = _loader.GetString(key);
            return string.IsNullOrEmpty(value) ? key : value;
        }
        catch (System.Runtime.InteropServices.COMException)
        {
            return key; // not in any language (MRT reports "named resource not found")
        }
    }
}
