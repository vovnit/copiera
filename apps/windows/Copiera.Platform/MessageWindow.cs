using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Copiera.Platform;

/// <summary>A window message as seen by <see cref="MessageWindow"/> handlers.</summary>
public readonly record struct WindowMessage(uint Id, nuint WParam, nint LParam);

/// <summary>
/// A hidden top-level window that receives clipboard, hotkey and notification-area messages on the
/// UI thread. (A message-only window would not get the TaskbarCreated broadcast the tray icon needs.)
/// </summary>
public sealed unsafe class MessageWindow : IDisposable
{
    private const string ClassName = "Copiera.MessageWindow";
    private static readonly Dictionary<nint, MessageWindow> Windows = [];
    private readonly List<Func<WindowMessage, bool>> _handlers = [];
    private ushort _atom;

    public MessageWindow()
    {
        fixed (char* className = ClassName)
        {
            var hInstance = PInvoke.GetModuleHandle((char*)null);
            var wc = new WNDCLASSEXW
            {
                cbSize = (uint)sizeof(WNDCLASSEXW),
                lpfnWndProc = &WndProc,
                hInstance = (HINSTANCE)hInstance.Value,
                lpszClassName = className,
            };
            _atom = PInvoke.RegisterClassEx(in wc);
            if (_atom == 0)
            {
                throw new InvalidOperationException($"RegisterClassEx failed: {Marshal.GetLastPInvokeError()}");
            }

            Hwnd = PInvoke.CreateWindowEx(
                WINDOW_EX_STYLE.WS_EX_TOOLWINDOW,
                className,
                className,
                WINDOW_STYLE.WS_POPUP,
                0, 0, 0, 0,
                HWND.Null,
                HMENU.Null,
                (HINSTANCE)hInstance.Value,
                null);
        }
        if (Hwnd.IsNull)
        {
            throw new InvalidOperationException($"CreateWindowEx failed: {Marshal.GetLastPInvokeError()}");
        }
        Windows[Hwnd] = this;
    }

    public nint Handle => Hwnd;

    internal HWND Hwnd { get; }

    /// <summary>Adds a handler; it returns true when it consumed the message.</summary>
    public void AddHandler(Func<WindowMessage, bool> handler) => _handlers.Add(handler);

    public void Dispose()
    {
        if (_atom == 0)
        {
            return;
        }
        Windows.Remove(Hwnd);
        PInvoke.DestroyWindow(Hwnd);
        fixed (char* className = ClassName)
        {
            PInvoke.UnregisterClass(className, (HINSTANCE)PInvoke.GetModuleHandle((char*)null).Value);
        }
        _atom = 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT WndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        if (Windows.TryGetValue(hwnd, out var window))
        {
            var message = new WindowMessage(msg, wParam.Value, lParam.Value);
            foreach (var handler in window._handlers)
            {
                try
                {
                    if (handler(message))
                    {
                        return new LRESULT(0);
                    }
                }
                catch (Exception e)
                {
                    // Exceptions must not cross the native boundary.
                    System.Diagnostics.Trace.TraceError($"Copiera window message {msg:X}: {e}");
                }
            }
        }
        return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
    }
}
