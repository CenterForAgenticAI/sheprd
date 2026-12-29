package org.sheprd.model

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.descriptors.PrimitiveKind
import kotlinx.serialization.descriptors.PrimitiveSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.JsonContentPolymorphicSerializer
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive

/** Interactive ACP agent sign-in state carried in [Transcript.auth] (revision 9). */
@Serializable
data class AuthPrompt(
    val agent: String,
    @SerialName("agent_name") val agentName: String,
    val methods: List<AuthOption> = emptyList(),
    val state: AuthState,
)

@Serializable
data class AuthOption(
    val id: String,
    val name: String,
    val description: String? = null,
    val kind: AuthMethodKind = AuthMethodKind.OTHER,
)

@Serializable(with = AuthMethodKind.Serializer::class)
enum class AuthMethodKind(val wire: String) {
    OAUTH("oauth"), DEVICE_CODE("device_code"), API_KEY("api_key"), OTHER("other");

    /** Reads an unknown kind as [OTHER], so a newer daemon cannot make a whole transcript unreadable. */
    object Serializer : KSerializer<AuthMethodKind> {
        override val descriptor = PrimitiveSerialDescriptor("AuthMethodKind", PrimitiveKind.STRING)
        override fun serialize(encoder: Encoder, value: AuthMethodKind) = encoder.encodeString(value.wire)
        override fun deserialize(decoder: Decoder): AuthMethodKind {
            val raw = decoder.decodeString()
            // Older daemons send OAuth as "o_auth".
            if (raw == "o_auth") return OAUTH
            return entries.firstOrNull { it.wire == raw } ?: OTHER
        }
    }
}

@Serializable(with = AuthState.Serializer::class)
sealed class AuthState {
    @Serializable
    data class Required(val message: String) : AuthState()

    @Serializable
    data class InProgress(
        @SerialName("method_id") val methodId: String,
        val url: String? = null,
        @SerialName("user_code") val userCode: String? = null,
        val instructions: String,
        @SerialName("expects_code") val expectsCode: Boolean = false,
        @SerialName("code_label") val codeLabel: String? = null,
    ) : AuthState()

    @Serializable
    data class Failed(val message: String) : AuthState()

    object Serializer : JsonContentPolymorphicSerializer<AuthState>(AuthState::class) {
        override fun selectDeserializer(element: JsonElement) =
            when (element.jsonObject["phase"]?.jsonPrimitive?.content) {
                "required" -> Required.serializer()
                "in_progress" -> InProgress.serializer()
                "failed" -> Failed.serializer()
                else -> Required.serializer()
            }
    }
}
