package org.sheprd.model

import java.net.URI

/** What kind of address a computer's origin is, for its page and `links` to label (iOS `OriginKind`). */
enum class OriginKind(val label: String) {
    /** Tailscale's CGNAT range (100.64.0.0/10), its IPv6 prefix (fd7a:115c:a1e0::/48), or `*.ts.net`. */
    TAILSCALE("Tailscale"),

    /** A private or link-local address on the local network. */
    LOCAL_NETWORK("Local network"),

    /** A Bonjour name, `HOST.local`. */
    LOCAL_NAME("Local name"),

    /** The computer itself, which a phone cannot reach. */
    LOOPBACK("This computer"),
    OTHER("Address"),
    ;

    companion object {
        /** The host of [origin], without IPv6 brackets; null when it has none. */
        fun host(origin: String): String? =
            runCatching { URI(origin).host }.getOrNull()?.removePrefix("[")?.removeSuffix("]")?.takeIf { it.isNotEmpty() }

        fun of(origin: String): OriginKind = host(origin)?.let(::ofHost) ?: OTHER

        fun ofHost(raw: String): OriginKind {
            val host = raw.removePrefix("[").removeSuffix("]").lowercase()
            return when {
                host == "localhost" -> LOOPBACK
                host.endsWith(".ts.net") -> TAILSCALE
                host.endsWith(".local") -> LOCAL_NAME
                else -> ipv4(host)?.let(::ofV4) ?: ipv6(host.substringBefore('%'))?.let(::ofV6) ?: OTHER
            }
        }

        private fun ipv4(host: String): IntArray? {
            val parts = host.split('.')
            if (parts.size != 4) return null
            return IntArray(4) { i -> parts[i].toIntOrNull()?.takeIf { it in 0..255 && parts[i].length <= 3 } ?: return null }
        }

        private fun ofV4(b: IntArray): OriginKind = when {
            b[0] == 127 -> LOOPBACK
            b[0] == 100 && b[1] in 64..127 -> TAILSCALE
            b[0] == 10 || (b[0] == 192 && b[1] == 168) || (b[0] == 172 && b[1] in 16..31) || (b[0] == 169 && b[1] == 254) -> LOCAL_NETWORK
            else -> OTHER
        }

        /** An IPv6 literal's 16 bytes; parsed only when it has a colon, so no name is ever looked up. */
        private fun ipv6(host: String): IntArray? {
            if (':' !in host || host.any { !(it.isLetterOrDigit() || it == ':' || it == '.') }) return null
            val bytes = runCatching { java.net.InetAddress.getByName(host).address }.getOrNull() ?: return null
            return IntArray(bytes.size) { bytes[it].toInt() and 0xff }
        }

        private fun ofV6(b: IntArray): OriginKind {
            if (b.size == 4) return ofV4(b)
            if (b.take(15).all { it == 0 } && b[15] == 1) return LOOPBACK
            // IPv4-mapped (::ffff:a.b.c.d).
            if (b.take(10).all { it == 0 } && b[10] == 0xff && b[11] == 0xff) return ofV4(b.copyOfRange(12, 16))
            if (b.take(6) == listOf(0xfd, 0x7a, 0x11, 0x5c, 0xa1, 0xe0)) return TAILSCALE
            // Unique local (fc00::/7) and link-local (fe80::/10).
            if (b[0] and 0xfe == 0xfc || (b[0] == 0xfe && b[1] and 0xc0 == 0x80)) return LOCAL_NETWORK
            return OTHER
        }
    }
}
