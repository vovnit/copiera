using System.Runtime.InteropServices;
using Copiera.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.Storage;
using Windows.Storage.Streams;

namespace Copiera.Platform;

/// <summary>Puts history items back on the clipboard.</summary>
public static class ClipboardWriter
{
    /// <summary>
    /// Sensitive items are kept out of Windows clipboard history and cloud clipboard and are marked
    /// for other clipboard managers to skip. They are not flushed, so they leave the clipboard when
    /// Copiera quits.
    /// </summary>
    public static async Task WriteAsync(ClipContent content, bool plainText)
    {
        var package = new DataPackage { RequestedOperation = DataPackageOperation.Copy };
        if (content.Text is { } text)
        {
            package.SetText(text);
        }
        if (!plainText)
        {
            if (content.Html is { } html)
            {
                package.SetHtmlFormat(HtmlFormatHelper.CreateHtmlFormat(html));
            }
            if (content.ImagePath is { } image)
            {
                package.SetBitmap(RandomAccessStreamReference.CreateFromFile(await StorageFile.GetFileFromPathAsync(image)));
            }
            if (content.Files.Length > 0)
            {
                var items = new List<IStorageItem>();
                foreach (var path in content.Files)
                {
                    try
                    {
                        items.Add(Directory.Exists(path)
                            ? await StorageFolder.GetFolderFromPathAsync(path)
                            : await StorageFile.GetFileFromPathAsync(path));
                    }
                    catch (Exception e) when (e is FileNotFoundException or UnauthorizedAccessException)
                    {
                        // Moved or deleted since it was copied: paste the rest.
                    }
                }
                if (items.Count > 0)
                {
                    package.SetStorageItems(items, readOnly: true);
                }
                if (content.Text is null)
                {
                    package.SetText(string.Join(Environment.NewLine, content.Files));
                }
            }
        }

        if (content.Sensitive)
        {
            using var marker = new InMemoryRandomAccessStream();
            using (var writer = new DataWriter(marker))
            {
                writer.WriteUInt32(0);
                await writer.StoreAsync();
                writer.DetachStream();
            }
            package.SetData(PrivacyFormats.ExcludeFromMonitors, marker.CloneStream());
            Clipboard.SetContentWithOptions(package, new ClipboardContentOptions { IsAllowedInHistory = false, IsRoamable = false });
            return;
        }

        Clipboard.SetContent(package);
        try
        {
            Clipboard.Flush(); // Keep it available after Copiera quits.
        }
        catch (COMException)
        {
            // Another app opened the clipboard right away; the content is set either way.
        }
    }
}
