package io.github.vovnit.copiera.data

import android.annotation.SuppressLint
import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.util.Base64
import android.util.Log
import androidx.core.content.edit
import io.github.vovnit.copiera.core.SecretStore
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Secrets (sync key, WebDAV password) encrypted with an AES-256-GCM key that never leaves the
 * Android Keystore (hardware-backed where available). Ciphertexts live in private preferences,
 * which are excluded from backups.
 */
class KeystoreSecretStore(context: Context) : SecretStore {
    private val prefs = context.getSharedPreferences("copiera.secrets", Context.MODE_PRIVATE)

    private fun key(): SecretKey {
        val keyStore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keyStore.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        // Prefer the StrongBox secure element; most devices without one still have a TEE.
        return try {
            generate(strongBox = true)
        } catch (_: StrongBoxUnavailableException) {
            generate(strongBox = false)
        }
    }

    private fun generate(strongBox: Boolean): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setIsStrongBoxBacked(strongBox)
                .build(),
        )
        return generator.generateKey()
    }

    override fun get(key: String): ByteArray? {
        val stored = prefs.getString(key, null) ?: return null
        return try {
            val raw = Base64.decode(stored, Base64.NO_WRAP)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, raw, 0, IV_SIZE))
            cipher.doFinal(raw, IV_SIZE, raw.size - IV_SIZE)
        } catch (e: Exception) {
            Log.w(TAG, "cannot decrypt $key", e)
            null
        }
    }

    // commit(), not apply(): the engine must know the secret is on disk before relying on it.
    @SuppressLint("ApplySharedPref", "UseKtx")
    override fun set(key: String, value: ByteArray): Boolean = try {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        val out = cipher.iv + cipher.doFinal(value)
        prefs.edit().putString(key, Base64.encodeToString(out, Base64.NO_WRAP)).commit()
    } catch (e: Exception) {
        Log.w(TAG, "cannot encrypt $key", e)
        false
    }

    override fun delete(key: String) {
        prefs.edit { remove(key) }
    }

    private companion object {
        const val TAG = "Copiera"
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "copiera.secrets"
        const val TRANSFORMATION = "AES/GCM/NoPadding"
        const val IV_SIZE = 12
    }
}
