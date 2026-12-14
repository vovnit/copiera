using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Copiera.Core;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics.Imaging;
using Windows.Storage;
using Windows.Storage.Streams;
using Windows.Win32;

namespace Copiera.Platform;

/// <summary>
/// Saves everything copied on the system into the engine. Listens for WM_CLIPBOARDUPDATE, waits for
/// the owner to finish writing, skips our own writes and content marked private by password
/// managers, then reads the clipboard through WinRT.
/// </summary>
public sealed class ClipboardMonitor : IDisposable
{
    private const uint ThumbnailSize = 480;
    private static readonly TimeSpan Settle = TimeSpan.FromMilliseconds(60);
    private readonly MessageWindow _window;
    private readonly ICopieraEngine _engine;
    private bool _listening;
    private uint _lastSequence;

    public ClipboardMonitor(MessageWindow window, ICopieraEngine engine)
    {
        _window = window;
        _engine = engine;
        window.AddHandler(message =>
        {
            if (message.Id != PInvoke.WM_CLIPBOARDUPDATE)
            {
                return false;
            }
            _ = OnClipboardUpdateAsync();
            return true;
        });
        _listening = PInvoke.AddClipboardFormatListener(window.Hwnd);
    }

    /// <summary>Raised when an item could not be read, for diagnostics.</summary>
    public event Action<Exception>? Failed;

    public void Dispose()
    {
        if (_listening)
        {
            PInvoke.RemoveClipboardFormatListener(_window.Hwnd);
            _listening = false;
        }
    }

    private async Task OnClipboardUpdateAsync()
    {
        var sequence = PInvoke.GetClipboardSequenceNumber();
        if (sequence == _lastSequence)
        {
            return;
        }
        _lastSequence = sequence;

        // Many apps write several formats one after another: wait until they are done.
        await Task.Delay(Settle);
        if (PInvoke.GetClipboardSequenceNumber() != sequence)
        {
            return; // A newer update is on its way.
        }

        var settings = _engine.Settings();
        if (!settings.CaptureEnabled)
        {
            return;
        }
        var source = SourceApp.OfClipboardOwner();
        if (source?.ProcessId == (uint)Environment.ProcessId)
        {
            return; // Our own write: the engine already moved that item to the front.
        }
        if (source is { } app && settings.ExcludedApps.Contains(app.Id, StringComparer.OrdinalIgnoreCase))
        {
            return;
        }
        var concealed = PrivacyFormats.IsMarkedPrivate();
        if (concealed && settings.IgnoreConcealed)
        {
            return; // Do not even read a password manager's content.
        }

        try
        {
            var request = await ReadAsync(settings.MaxImageMb);
            if (request is null)
            {
                return;
            }
            _engine.Capture(request with { SourceAppId = source?.Id, SourceAppName = source?.Name, Concealed = concealed });
        }
        catch (Exception e) when (e is COMException or CopieraException or IOException)
        {
            Failed?.Invoke(e);
        }
    }

    private static async Task<CaptureRequest?> ReadAsync(uint maxImageMb)
    {
        var view = await Retry(Clipboard.GetContent);

        if (view.Contains(StandardDataFormats.StorageItems))
        {
            var items = await view.GetStorageItemsAsync();
            var files = items.Select(i => i.Path).Where(p => !string.IsNullOrEmpty(p)).ToArray();
            if (files.Length > 0)
            {
                return new CaptureRequest(Files: files);
            }
        }

        string? text = view.Contains(StandardDataFormats.Text) ? await view.GetTextAsync() : null;
        if (string.IsNullOrEmpty(text) && view.Contains(StandardDataFormats.Bitmap))
        {
            return await ReadImageAsync(await view.GetBitmapAsync(), maxImageMb);
        }
        if (string.IsNullOrEmpty(text))
        {
            return null;
        }

        string? html = null;
        if (view.Contains(StandardDataFormats.Html))
        {
            html = HtmlFormatHelper.GetStaticFragment(await view.GetHtmlFormatAsync());
        }
        return new CaptureRequest(Text: text, Html: string.IsNullOrWhiteSpace(html) ? null : html, Files: []);
    }

    private static async Task<CaptureRequest?> ReadImageAsync(RandomAccessStreamReference reference, uint maxImageMb)
    {
        using var stream = await reference.OpenReadAsync();
        if (maxImageMb > 0 && stream.Size > (ulong)maxImageMb * 1024 * 1024 * 4)
        {
            return null; // Far beyond the limit even after PNG compression.
        }
        var decoder = await BitmapDecoder.CreateAsync(stream);
        var png = await EncodePngAsync(decoder, new BitmapTransform());

        var scale = Math.Min(1.0, (double)ThumbnailSize / Math.Max(decoder.OrientedPixelWidth, decoder.OrientedPixelHeight));
        byte[]? thumbnail = null;
        if (scale < 1.0)
        {
            thumbnail = await EncodePngAsync(decoder, new BitmapTransform
            {
                ScaledWidth = Math.Max(1, (uint)(decoder.PixelWidth * scale)),
                ScaledHeight = Math.Max(1, (uint)(decoder.PixelHeight * scale)),
                InterpolationMode = BitmapInterpolationMode.Fant,
            });
        }
        return new CaptureRequest(
            ImagePng: png,
            ImageThumbnailPng: thumbnail,
            ImageWidth: decoder.OrientedPixelWidth,
            ImageHeight: decoder.OrientedPixelHeight,
            Files: []);
    }

    private static async Task<byte[]> EncodePngAsync(BitmapDecoder decoder, BitmapTransform transform)
    {
        using var pixels = await decoder.GetSoftwareBitmapAsync(
            BitmapPixelFormat.Bgra8,
            BitmapAlphaMode.Premultiplied,
            transform,
            ExifOrientationMode.RespectExifOrientation,
            ColorManagementMode.ColorManageToSRgb);
        using var output = new InMemoryRandomAccessStream();
        var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, output);
        encoder.SetSoftwareBitmap(pixels);
        await encoder.FlushAsync();
        var buffer = new Windows.Storage.Streams.Buffer((uint)output.Size);
        await output.GetInputStreamAt(0).ReadAsync(buffer, buffer.Capacity, InputStreamOptions.None);
        return buffer.ToArray();
    }

    /// <summary>The clipboard is briefly locked while another app writes to it.</summary>
    private static async Task<T> Retry<T>(Func<T> read)
    {
        for (var attempt = 0; ; attempt++)
        {
            try
            {
                return read();
            }
            catch (COMException) when (attempt < 4)
            {
                await Task.Delay(40 * (attempt + 1));
            }
        }
    }
}
