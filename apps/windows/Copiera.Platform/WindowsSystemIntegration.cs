using Copiera.Core;
using Copiera.Presentation;
using Windows.Storage.Pickers;

namespace Copiera.Platform;

/// <summary>Settings that Windows applies: the shortcut, launch at login and the folder picker.</summary>
public sealed class WindowsSystemIntegration(HotKeyService hotKeys, Func<nint> ownerWindow) : ISystemIntegration
{
    public bool ApplyShortcut(Shortcut shortcut) => hotKeys.Register(shortcut);

    public Task<bool> GetLaunchAtLoginAsync() => LaunchAtLogin.GetAsync();

    public Task<bool> SetLaunchAtLoginAsync(bool enabled) => LaunchAtLogin.SetAsync(enabled);

    public async Task<string?> PickFolderAsync()
    {
        var picker = new FolderPicker { SuggestedStartLocation = PickerLocationId.DocumentsLibrary };
        picker.FileTypeFilter.Add("*");
        WinRT.Interop.InitializeWithWindow.Initialize(picker, ownerWindow());
        var folder = await picker.PickSingleFolderAsync();
        return folder?.Path;
    }
}
