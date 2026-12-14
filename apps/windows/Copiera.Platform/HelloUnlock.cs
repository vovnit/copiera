using System.Runtime.InteropServices.WindowsRuntime;
using System.Security.Cryptography;
using Copiera.Core;
using Copiera.Presentation;
using Windows.Security.Credentials;
using Windows.Security.Cryptography;

namespace Copiera.Platform;

/// <summary>
/// Windows Hello unlock for the vault. Hello keys can only sign, so the key that wraps the vault's
/// device key is derived from Hello's signature of a fixed challenge (RSA PKCS#1 v1.5 signatures
/// are deterministic). The wrapped key is kept in the DPAPI store. Removing or resetting Hello
/// makes the signature unavailable, and the passcode is needed again.
/// </summary>
public sealed class HelloUnlock(ICopieraEngine engine, SecretStore secrets) : IDeviceUnlock
{
    private const string CredentialName = "Copiera vault";
    private const string SecretKey = "vault.hello-wrapped-device-key";
    private const int NonceSize = 12;
    private const int TagSize = 16;
    private static readonly byte[] Challenge = "copiera.vault.device-unlock.v1"u8.ToArray();

    public bool IsEnabled => secrets.Get(SecretKey) is not null;

    public async Task<bool> IsAvailableAsync() => await KeyCredentialManager.IsSupportedAsync();

    public async Task<bool> EnableAsync()
    {
        var created = await KeyCredentialManager.RequestCreateAsync(CredentialName, KeyCredentialCreationOption.ReplaceExisting);
        if (created.Status != KeyCredentialStatus.Success)
        {
            return false;
        }
        var wrappingKey = await DeriveKeyAsync(created.Credential);
        if (wrappingKey is null)
        {
            return false;
        }
        var deviceKey = engine.VaultEnableDeviceUnlock();
        try
        {
            if (secrets.Set(SecretKey, Seal(wrappingKey, deviceKey)))
            {
                return true;
            }
            engine.VaultDisableDeviceUnlock();
            return false;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(deviceKey);
            CryptographicOperations.ZeroMemory(wrappingKey);
        }
    }

    public void Disable()
    {
        secrets.Delete(SecretKey);
        try
        {
            engine.VaultDisableDeviceUnlock();
        }
        catch (CopieraException)
        {
            // No vault any more: nothing to disable.
        }
        _ = KeyCredentialManager.DeleteAsync(CredentialName);
    }

    public async Task<bool> UnlockAsync()
    {
        if (secrets.Get(SecretKey) is not { } sealedKey)
        {
            return false;
        }
        var opened = await KeyCredentialManager.OpenAsync(CredentialName);
        if (opened.Status == KeyCredentialStatus.NotFound)
        {
            Disable(); // Hello was reset.
            return false;
        }
        if (opened.Status != KeyCredentialStatus.Success || await DeriveKeyAsync(opened.Credential) is not { } wrappingKey)
        {
            return false;
        }

        byte[] deviceKey;
        try
        {
            deviceKey = Open(wrappingKey, sealedKey);
        }
        catch (CryptographicException)
        {
            Disable(); // A different Hello key now answers to this name.
            return false;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(wrappingKey);
        }

        try
        {
            engine.VaultUnlockWithDeviceKey(deviceKey);
            return true;
        }
        catch (CopieraException.DeviceKeyInvalid)
        {
            Disable(); // The passcode changed or the vault was reset.
            return false;
        }
        finally
        {
            CryptographicOperations.ZeroMemory(deviceKey);
        }
    }

    private static async Task<byte[]?> DeriveKeyAsync(KeyCredential credential)
    {
        var signed = await credential.RequestSignAsync(CryptographicBuffer.CreateFromByteArray(Challenge));
        if (signed.Status != KeyCredentialStatus.Success)
        {
            return null;
        }
        var signature = signed.Result.ToArray();
        var key = SHA256.HashData(signature);
        CryptographicOperations.ZeroMemory(signature);
        return key;
    }

    private static byte[] Seal(byte[] key, byte[] plaintext)
    {
        var output = new byte[NonceSize + TagSize + plaintext.Length];
        var nonce = output.AsSpan(0, NonceSize);
        RandomNumberGenerator.Fill(nonce);
        using var aes = new AesGcm(key, TagSize);
        aes.Encrypt(nonce, plaintext, output.AsSpan(NonceSize + TagSize), output.AsSpan(NonceSize, TagSize));
        return output;
    }

    private static byte[] Open(byte[] key, byte[] sealedData)
    {
        if (sealedData.Length <= NonceSize + TagSize)
        {
            throw new CryptographicException("Truncated device key");
        }
        var plaintext = new byte[sealedData.Length - NonceSize - TagSize];
        using var aes = new AesGcm(key, TagSize);
        aes.Decrypt(
            sealedData.AsSpan(0, NonceSize),
            sealedData.AsSpan(NonceSize + TagSize),
            sealedData.AsSpan(NonceSize, TagSize),
            plaintext);
        return plaintext;
    }
}
