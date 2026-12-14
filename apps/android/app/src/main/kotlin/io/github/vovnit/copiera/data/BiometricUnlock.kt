package io.github.vovnit.copiera.data

import android.content.Context
import android.os.Build
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricManager.Authenticators.BIOMETRIC_STRONG
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.core.content.edit
import androidx.fragment.app.FragmentActivity
import io.github.vovnit.copiera.R
import io.github.vovnit.copiera.core.CopieraEngine
import io.github.vovnit.copiera.core.CopieraException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec
import kotlin.coroutines.resume
import kotlinx.coroutines.suspendCancellableCoroutine

/**
 * Fingerprint / face unlock for the vault. The engine's device key is encrypted with a Keystore
 * key that can only be used right after a strong biometric check, and is invalidated when a new
 * biometric is enrolled (then the passcode is needed again).
 */
object BiometricUnlock {
    private const val ALIAS = "copiera.vault.device"
    private const val PREFS = "copiera.biometric"
    private const val BLOB = "device-key"

    fun available(context: Context): Boolean =
        BiometricManager.from(context).canAuthenticate(BIOMETRIC_STRONG) == BiometricManager.BIOMETRIC_SUCCESS

    fun isEnabled(context: Context): Boolean = prefs(context).contains(BLOB)

    suspend fun enable(activity: FragmentActivity, engine: CopieraEngine): Boolean {
        val deviceKey = engine.vaultEnableDeviceUnlock()
        val cipher = Cipher.getInstance(TRANSFORMATION).apply { init(Cipher.ENCRYPT_MODE, createKey()) }
        val authenticated = authenticate(activity, cipher, activity.getString(R.string.biometric_enable_title))
        if (authenticated == null) {
            engine.vaultDisableDeviceUnlock()
            return false
        }
        val sealed = authenticated.iv + authenticated.doFinal(deviceKey)
        prefs(activity).edit { putString(BLOB, Base64.encodeToString(sealed, Base64.NO_WRAP)) }
        return true
    }

    /** Returns true when the vault was unlocked. */
    suspend fun unlock(activity: FragmentActivity, engine: CopieraEngine): Boolean {
        val stored = prefs(activity).getString(BLOB, null) ?: return false
        val sealed = Base64.decode(stored, Base64.NO_WRAP)
        val cipher = try {
            val key = keyStore().getKey(ALIAS, null) as? SecretKey ?: return false.also { disable(activity, engine) }
            Cipher.getInstance(TRANSFORMATION).apply {
                init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, sealed, 0, IV_SIZE))
            }
        } catch (_: KeyPermanentlyInvalidatedException) {
            disable(activity, engine)
            return false
        }
        val authenticated = authenticate(activity, cipher, activity.getString(R.string.unlock_title)) ?: return false
        return try {
            engine.vaultUnlockWithDeviceKey(authenticated.doFinal(sealed, IV_SIZE, sealed.size - IV_SIZE))
            true
        } catch (_: CopieraException.DeviceKeyInvalid) {
            disable(activity, engine)
            false
        }
    }

    fun disable(context: Context, engine: CopieraEngine) {
        prefs(context).edit { remove(BLOB) }
        try {
            keyStore().deleteEntry(ALIAS)
        } catch (_: Exception) {
            // already gone
        }
        try {
            engine.vaultDisableDeviceUnlock()
        } catch (_: CopieraException) {
            // vault reset meanwhile
        }
    }

    private suspend fun authenticate(activity: FragmentActivity, cipher: Cipher, title: String): Cipher? =
        suspendCancellableCoroutine { continuation ->
            val prompt = BiometricPrompt(
                activity,
                ContextCompat.getMainExecutor(activity),
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        if (continuation.isActive) continuation.resume(result.cryptoObject?.cipher)
                    }

                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                        if (continuation.isActive) continuation.resume(null)
                    }
                },
            )
            val info = BiometricPrompt.PromptInfo.Builder()
                .setTitle(title)
                .setNegativeButtonText(activity.getString(R.string.use_passcode))
                .setAllowedAuthenticators(BIOMETRIC_STRONG)
                .build()
            prompt.authenticate(info, BiometricPrompt.CryptoObject(cipher))
            continuation.invokeOnCancellation { prompt.cancelAuthentication() }
        }

    private fun createKey(): SecretKey {
        keyStore().deleteEntry(ALIAS)
        val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .setUserAuthenticationRequired(true)
            .setInvalidatedByBiometricEnrollment(true)
            .apply {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                    setUserAuthenticationParameters(0, KeyProperties.AUTH_BIOMETRIC_STRONG)
                }
            }
            .build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE).apply { init(spec) }.generateKey()
    }

    private fun keyStore() = KeyStore.getInstance(KEYSTORE).apply { load(null) }

    private fun prefs(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

    private const val KEYSTORE = "AndroidKeyStore"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val IV_SIZE = 12
}
