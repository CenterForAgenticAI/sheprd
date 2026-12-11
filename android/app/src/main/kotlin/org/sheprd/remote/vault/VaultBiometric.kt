package org.sheprd.remote.vault

import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings
import androidx.biometric.BiometricManager
import androidx.biometric.BiometricPrompt
import androidx.core.content.ContextCompat
import androidx.fragment.app.FragmentActivity
import kotlinx.coroutines.suspendCancellableCoroutine
import javax.crypto.Cipher
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

enum class VaultBiometricAvailability {
    READY,

    /** The phone has a strong sensor but nothing enrolled. */
    NONE_ENROLLED,

    /** No strong biometric hardware: this phone cannot hold a vault. */
    NO_HARDWARE,

    UNAVAILABLE,
}

/**
 * The vault's `BiometricPrompt`: strong biometrics only, never the device PIN,
 * always with a `CryptoObject` so the Keystore key, not the app, enforces it.
 */
object VaultBiometric {
    private const val ALLOWED = BiometricManager.Authenticators.BIOMETRIC_STRONG

    fun availability(context: Context): VaultBiometricAvailability =
        when (BiometricManager.from(context).canAuthenticate(ALLOWED)) {
            BiometricManager.BIOMETRIC_SUCCESS -> VaultBiometricAvailability.READY
            BiometricManager.BIOMETRIC_ERROR_NONE_ENROLLED -> VaultBiometricAvailability.NONE_ENROLLED
            BiometricManager.BIOMETRIC_ERROR_NO_HARDWARE -> VaultBiometricAvailability.NO_HARDWARE
            else -> VaultBiometricAvailability.UNAVAILABLE
        }

    /** Opens Android's fingerprint or face enrollment, asking for a strong biometric where the system supports it. */
    fun enrollIntent(): Intent =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Intent(Settings.ACTION_BIOMETRIC_ENROLL)
                .putExtra(Settings.EXTRA_BIOMETRIC_AUTHENTICATORS_ALLOWED, ALLOWED)
        } else {
            Intent(Settings.ACTION_SECURITY_SETTINGS)
        }

    fun authorizer(activity: FragmentActivity): VaultAuthorizer = VaultAuthorizer { cipher, purpose ->
        when (availability(activity)) {
            VaultBiometricAvailability.READY -> prompt(activity, cipher, purpose)
            VaultBiometricAvailability.NONE_ENROLLED -> throw VaultAccessException.NoStrongBiometric(canEnroll = true)
            else -> throw VaultAccessException.NoStrongBiometric(canEnroll = false)
        }
    }

    private suspend fun prompt(activity: FragmentActivity, cipher: Cipher, purpose: VaultPurpose): Cipher =
        suspendCancellableCoroutine { cont ->
            val callback = object : BiometricPrompt.AuthenticationCallback() {
                override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                    val authorized = result.cryptoObject?.cipher
                    if (!cont.isActive) return
                    if (authorized != null) {
                        cont.resume(authorized)
                    } else {
                        cont.resumeWithException(VaultAccessException.Unavailable("The biometric prompt returned no key"))
                    }
                }

                override fun onAuthenticationError(errorCode: Int, errString: CharSequence) {
                    if (cont.isActive) cont.resumeWithException(errorFor(errorCode, errString))
                }
            }
            val prompt = BiometricPrompt(activity, ContextCompat.getMainExecutor(activity), callback)
            val (title, subtitle) = when (purpose) {
                VaultPurpose.CREATE -> "Create Vault" to "Your fingerprint or face seals the vault key on this phone."
                VaultPurpose.SAVE -> "Save Secret" to "Confirm it's you to seal this value."
                VaultPurpose.VIEW -> "Show Secret" to "Confirm it's you to show this value for 30 seconds."
                VaultPurpose.DELIVER -> "Send Secret" to "Confirm it's you to send this value to the computer."
            }
            val info = BiometricPrompt.PromptInfo.Builder()
                .setTitle(title)
                .setSubtitle(subtitle)
                .setAllowedAuthenticators(ALLOWED)
                .setNegativeButtonText("Cancel")
                .build()
            prompt.authenticate(info, BiometricPrompt.CryptoObject(cipher))
            cont.invokeOnCancellation { prompt.cancelAuthentication() }
        }

    private fun errorFor(code: Int, message: CharSequence): VaultAccessException = when (code) {
        BiometricPrompt.ERROR_USER_CANCELED,
        BiometricPrompt.ERROR_NEGATIVE_BUTTON,
        BiometricPrompt.ERROR_CANCELED,
        -> VaultAccessException.Cancelled()
        BiometricPrompt.ERROR_NO_BIOMETRICS -> VaultAccessException.NoStrongBiometric(canEnroll = true)
        BiometricPrompt.ERROR_HW_NOT_PRESENT -> VaultAccessException.NoStrongBiometric(canEnroll = false)
        else -> VaultAccessException.Unavailable(message.toString())
    }
}
