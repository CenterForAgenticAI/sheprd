package org.sheprd.model

/** What people call a picture's format. Matches iOS `PictureType`. */
object PictureType {
    /** The name of a picture's MIME type, such as `GIF` for `image/gif`, or null when it is not a picture's. */
    fun label(mimeType: String): String? {
        val essence = mimeType.substringBefore(';').trim().lowercase()
        if (!essence.startsWith("image/")) return null
        return when (val name = essence.removePrefix("image/")) {
            "" -> null
            "jpg", "jpeg" -> "JPEG"
            "webp" -> "WebP"
            "svg+xml" -> "SVG"
            else -> name.uppercase()
        }
    }
}
